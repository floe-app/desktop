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
