import importlib.util
import unittest
from pathlib import Path

module_path = Path(__file__).resolve().parents[1] / 'inspect-take.py'
spec = importlib.util.spec_from_file_location('inspect_take', module_path)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class PacketTiming(unittest.TestCase):
    def test_gaps_are_media_intervals_not_guessed_dropped_frames(self):
        r = module.packet_timing(['0.000', '0.033', '0.067', '0.167'], 30)
        self.assertEqual((r['packets'], r['max_interval_ms'], r['gaps_over_1_5_nominal_frames']), (4, 100, 1))

    def test_missing_resets_reference_and_unknown_rate_stays_unknown(self):
        r = module.packet_timing(['N/A', '0', '0', 'N/A', '1234'], 0)
        self.assertEqual((r['missing_dts'], r['nonincreasing_dts']), (2, 1))
        self.assertIsNone(r['gaps_over_1_5_nominal_frames'])
        self.assertIsNone(r['max_interval_ms'])

    def test_long_gap_preserves_max_without_unbounded_histogram(self):
        r = module.packet_timing(['0', '120'], 30)
        self.assertEqual(r['max_interval_ms'], 120_000)
        self.assertEqual(r['p95_interval_ms_capped_at_60000'], 60_000)


class PresentationSkew(unittest.TestCase):
    def test_twelve_minutes_distinguish_constant_offset_from_drift(self):
        # Endpoints in presentation order need not arrive in that order (B frames).
        video = module.packet_span(['pts_time=719.98|duration_time=0.02', 'pts_time=0|duration_time=0.02'])
        def audio(last):
            return module.packet_span(['pts_time=0.05|duration_time=0.02', f'pts_time={last}|duration_time=0.02'])
        self.assertEqual(module.av_skew(video, audio(720.03)),
                         dict(start_skew_ms=50, end_skew_ms=50, span_difference_ms=0))
        self.assertEqual(module.av_skew(video, audio(720.13)),
                         dict(start_skew_ms=50, end_skew_ms=150, span_difference_ms=100))
        self.assertIsNone(module.av_skew(video, module.packet_span([])))
        self.assertIsNone(module.packet_span(['pts_time=0|duration_time=0.02', 'pts_time=1|duration_time=N/A']))
