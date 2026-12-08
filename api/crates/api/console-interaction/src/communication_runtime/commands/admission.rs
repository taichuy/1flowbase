use super::*;
use control_plane::notifications::CommunicationCommandIntent;
use domain::CommunicationConversationScope;
use std::collections::BTreeSet;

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
        let result = tokio::select! {
            _ = stop.changed() => return,
            result = admit_with_wakes(state, key, wakes) => result,
        };
        match result {
            Ok(true) => backoff.reset(),
            Ok(false) => {}
            Err(error) => {
                backoff.reset();
                tracing::warn!(workspace_id=%key.0,instance_id=%key.1,%error,"communication command admission deferred");
            }
        }
        drop(lease);
        if !wait(&mut stop, &mut backoff, &wakes.admission).await {
            return;
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub async fn admit_available(state: &ApiState, key: (Uuid, Uuid)) -> Result<bool> {
    admit_with_wakes(state, key, &ChannelWakes::default()).await
}

// An unresolved command may remain a barrier after a nonempty scan. Use the base
// interval rather than spinning on a receipt owned by another worker.
async fn admit_with_wakes(
    state: &ApiState,
    key: (Uuid, Uuid),
    wakes: &ChannelWakes,
) -> Result<bool> {
    let _permit = match state
        .system_maintenance
        .try_enter_write(control_plane::system_recovery::SystemWriteOwner::CommunicationExecution)
    {
        Ok(permit) => permit,
        Err(_) => return Ok(false),
    };
    let candidates = state
        .notification_service
        .scan_pending_admissions(key.0, key.1, 100)
        .await?;
    let Some((binding, actor)) = admission_context(&candidates, async {
        let binding = active_binding(state, key).await?;
        let actor = actor_for_binding(&state.store, &binding).await?;
        Ok((binding, actor))
    })
    .await?
    else {
        return Ok(false);
    };
    let mut blocked = BTreeSet::new();
    for candidate in candidates {
        let conversation = candidate.conversation;
        if blocked.contains(&conversation.id) {
            continue;
        }
        ensure!(
            conversation.workspace_id == key.0 && conversation.instance_id == key.1,
            "command admission scope mismatch"
        );
        let scope = CommunicationConversationScope {
            workspace_id: key.0,
            instance_id: key.1,
            external_identity: conversation.external_identity,
            conversation_id: conversation.id,
        };
        if state
            .notification_service
            .pending_admissions(&scope)
            .await?
            .first()
            != Some(&candidate.input_id)
        {
            continue;
        }
        if let Some(request) = state
            .notification_service
            .command_for_input(&scope, candidate.input_id)
            .await?
        {
            if request.reply.is_none() {
                blocked.insert(scope.conversation_id);
            }
            continue;
        }
        let text = candidate.content.as_deref().unwrap_or_default();
        if !text.trim_start().starts_with('/') {
            if state
                .notification_service
                .admit_input(&scope, candidate.input_id)
                .await?
                .is_some()
            {
                wakes.turns.notify_one();
            }
            continue;
        }
        // Classification errors never fall through into ordinary Agent-flow input.
        let intent = state
            .notification_service
            .resolve_configured_command(&actor, &binding.config.commands, text)
            .await?;
        ensure!(
            !matches!(intent, CommunicationCommandIntent::Ordinary),
            "slash command classified as ordinary input"
        );
        state
            .notification_service
            .enqueue_command(&scope, candidate.input_id, intent)
            .await?;
        wakes.effects.notify_one();
        blocked.insert(scope.conversation_id);
    }
    Ok(true)
}
async fn admission_context<T, C>(
    candidates: &[T],
    authorize: impl std::future::Future<Output = Result<C>>,
) -> Result<Option<C>> {
    if candidates.is_empty() {
        Ok(None)
    } else {
        authorize.await.map(Some)
    }
}
#[cfg(test)]
#[path = "../_tests/admission.rs"]
mod tests;
