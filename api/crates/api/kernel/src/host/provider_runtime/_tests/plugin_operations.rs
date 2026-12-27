use super::*;
use domain::PluginTaskKind::{Disable, Enable, SwitchVersion};

#[tokio::test]
async fn waiter_loss_does_not_release_family_or_block_unrelated_operations() {
    let owner = PluginOperations::default();
    let (done, wait) = tokio::sync::oneshot::channel();
    let a = owner.reserve("a".into(), Enable).unwrap();
    let waiter = tokio::spawn(async move {
        let _operation = a;
        let _ = wait.await;
    });
    drop(waiter);
    let b = owner.reserve("b".into(), SwitchVersion).unwrap();
    assert_eq!(owner.snapshot()["a"], "enable");
    assert_eq!(owner.snapshot()["b"], "switch_version");
    assert!(owner.reserve("a".into(), Disable).is_err());
    drop(b);
    done.send(()).unwrap();
    tokio::task::yield_now().await;
    assert!(owner.snapshot().is_empty());
    assert!(owner.reserve("a".into(), Disable).is_ok());
}
