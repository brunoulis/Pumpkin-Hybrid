from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from tin_networks import player_position, walked_distance


class PlayerPositionTests(unittest.TestCase):
    def test_reads_coordinates_and_counts_only_walked_blocks(self):
        server = Mock()
        server.poll.return_value = None
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "server.log"
            log.touch()
            samples = [
                ("[8.5d, 150.0d, 8.5d]", (8.5, 150, 8.5)),
                ("[12.5d, 150d, 36.5d]", (12.5, 150, 36.5)),
            ]
            for raw, expected in samples:
                with patch("tin_networks.send") as send:
                    send.side_effect = lambda *_: log.write_text(
                        f"PumpkinBench has the following entity data: {raw}\n"
                    )
                    log.write_text("")
                    self.assertEqual(player_position(server, log, "PumpkinBench"), expected)
                    send.assert_called_once_with(server, "data get entity PumpkinBench Pos")
        self.assertEqual(walked_distance((12.5, 150, 8.5), samples[1][1]), 26)

    def test_rejects_teleport_only_wrong_lane_and_fall(self):
        start = (8.5, 150, 8.5)
        for end in ((8.5, 150, 10.5), (12.5, 150, 38.5), (8.5, 149, 38.5)):
            with self.subTest(end=end), self.assertRaises(ValueError):
                walked_distance(start, end)
