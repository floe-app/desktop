//! Floe's timer request is process-local. It does not change FFmpeg's timer.
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}
/// `TIMERR_NOERROR`, returned when the timer request succeeds.
const TIMERR_NOERROR: u32 = 0;
/// A 1 ms timer resolution request for this process, ended on drop if it succeeded.
pub(super) struct Period(pub bool);
impl Period {
    pub fn begin() -> Self {
        // SAFETY: only the successful request below owns a matching End call.
        Self(unsafe { timeBeginPeriod(1) } == TIMERR_NOERROR)
    }
}
impl Drop for Period {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: ends the 1 ms request that begin() made and that succeeded.
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}
