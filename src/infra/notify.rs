//! System notifications ("tus clips están listos"), so the user can switch windows while
//! a long job runs. A failure to notify is only logged: it must never break the job.

pub fn send(title: &str, body: &str) {
    let result = notify_rust::Notification::new()
        .appname("Nexora IA")
        .summary(title)
        .body(body)
        .show();
    if let Err(e) = result {
        crate::infra::diagnostics::write(&format!("notificación: {e}"));
    }
}
