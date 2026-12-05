use super::*;
use control_plane::{
    errors::ControlPlaneError,
    ports::{
        ClaimedCommunicationCommandResponse, CommunicationCommandRecord,
        CommunicationCommandSendOutcome,
    },
};
use domain::NotificationSource;
use serde_json::json;

pub(super) async fn run_current(
    source: Source,
    key: (Uuid, Uuid),
    mut stop: watch::Receiver<bool>,
    wakes: &ChannelWakes,
) {
    let mut backoff = IdleBackoff::new(POLL_INTERVAL);
    loop {
        if *stop.borrow() {
            return;
        }
        let Some(lease) = source.current_generation() else {
            return;
        };
        let state = &lease.state;
        match deliver_pending(state, key, stop.clone()).await {
            Ok(true) => {
                wakes.admission.notify_one();
                backoff.reset();
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                backoff.reset();
                tracing::warn!(workspace_id=%key.0,instance_id=%key.1,%error,"communication command response deferred");
            }
        }
        drop(lease);
        if !wait(&mut stop, &mut backoff, &wakes.delivery).await {
            return;
        }
    }
}

async fn deliver_pending(
    state: &ApiState,
    key: (Uuid, Uuid),
    mut stop: watch::Receiver<bool>,
) -> Result<bool> {
    let pending = {
        let _permit = match state.system_maintenance.try_enter_write(
            control_plane::system_recovery::SystemWriteOwner::CommunicationExecution,
        ) {
            Ok(permit) => permit,
            Err(_) => return Ok(false),
        };
        state
            .notification_service
            .pending_command_responses(key.0, key.1, 100)
            .await?
    };
    let mut worked = false;
    for record in pending {
        if *stop.borrow() {
            return Ok(false);
        }
        // One failed target does not suppress replies belonging to other conversations.
        match deliver(state, &record, &mut stop).await {
            Ok(done) => worked |= done,
            Err(error) => {
                tracing::warn!(event_id=%record.event_id,%error,"communication command response not completed");
            }
        }
    }
    Ok(worked)
}

async fn deliver(
    state: &ApiState,
    record: &CommunicationCommandRecord,
    stop: &mut watch::Receiver<bool>,
) -> Result<bool> {
    let scope = &record.scope;
    let binding = active_binding(state, (scope.workspace_id, scope.instance_id)).await?;
    let actor = actor_for_binding(&state.store, &binding).await?;
    let current = state
        .notification_service
        .active_session(scope)
        .await?
        .context("command reply session missing")?;
    if Some(current.id) != record.response_session_id {
        return Ok(false);
    }
    let activity = state
        .communication_activity
        .session(current.id, current.epoch)?;
    let _lease = activity.enter()?;
    let target = state
        .notification_service
        .command_response_target(scope, record.event_id)
        .await?
        .context("command response destination missing")?;
    ensure!(
        target.sender_id == scope.external_identity,
        "command response destination scope mismatch"
    );
    let permit = state.system_maintenance.try_enter_write(
        control_plane::system_recovery::SystemWriteOwner::CommunicationExecution,
    )?;
    // The session owner can cancel work before reservation without creating an unknown send.
    let claim = tokio::select! {
        biased;
        _ = stop.changed() => return Ok(false),
        _ = activity.cancelled() => return Ok(false),
        result = state.notification_service.reserve_command_response(scope,record.event_id) => result?,
    };
    let Some(claim) = claim else {
        return Ok(false);
    };
    let reply = claim
        .record
        .reply
        .as_ref()
        .context("reserved command reply missing")?;
    let send = state.notification_service.send_to(
        &actor,
        NotificationSource::Workflow,
        scope.instance_id,
        json!({"text":reply.text}),
        target,
    );
    tokio::pin!(send);
    let outcome = tokio::select! {
        biased;
        _ = stop.changed() => CommunicationCommandSendOutcome::Unknown,
        _ = activity.cancelled() => CommunicationCommandSendOutcome::Unknown,
        result = &mut send => match result { Ok(_)=>CommunicationCommandSendOutcome::Succeeded,Err(error)=>send_failure(&error) },
    };
    // Finite result recording is separate from handler ACK. Cancellation drops provider work;
    // already submitted sends remain unknown and are never automatically retried.
    record_outcome(state, &claim, outcome).await?;
    drop(permit);
    Ok(true)
}

async fn record_outcome(
    state: &ApiState,
    claim: &ClaimedCommunicationCommandResponse,
    outcome: CommunicationCommandSendOutcome,
) -> Result<()> {
    ensure!(
        state
            .notification_service
            .record_command_response(
                &claim.record.scope,
                claim.record.event_id,
                claim.claim_id,
                outcome
            )
            .await?,
        "command response claim lost"
    );
    Ok(())
}

test_support_item! { pub(super), []
fn send_failure(error: &anyhow::Error) -> CommunicationCommandSendOutcome {
    match error.downcast_ref::<ControlPlaneError>() {
        Some(
            ControlPlaneError::Conflict(_)
            | ControlPlaneError::InvalidInput(_)
            | ControlPlaneError::PermissionDenied(_)
            | ControlPlaneError::NotFound(_)
            | ControlPlaneError::UpstreamUnavailable(
                "provider_rejected" | "subscription_unavailable",
            ),
        ) => CommunicationCommandSendOutcome::Failed,
        _ => CommunicationCommandSendOutcome::Unknown,
    }
}
}
