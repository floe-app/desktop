//! Floe's timer request is process-local. It does not change FFmpeg's timer.
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}
pub(super) struct Period(pub bool);
impl Period {
    pub fn begin() -> Self {
        // SAFETY: only the successful request below owns a matching End call.
        Self(unsafe { timeBeginPeriod(1) } == 0)
    }
}
impl Drop for Period {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}
