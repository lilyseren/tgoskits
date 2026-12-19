//! Opt-in heartbeat using the original task and timed-wait services.
pub(crate) fn start() {
    if !ax_hal::boot::monitor::available() {
        return;
    }
    crate::thread::builder(alloc::string::String::from("boot-monitor"))
        .spawn(|| {
            loop {
                ax_hal::boot::monitor::heartbeat();
                crate::task::thread::current::sleep(core::time::Duration::from_millis(250));
            }
        })
        .expect("failed to start boot monitor heartbeat");
}
