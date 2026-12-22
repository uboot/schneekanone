import struct
import tempfile
import unittest
from pathlib import Path

from sprite_resources import read_resources, read_sprite_template


class SpriteResourcesTests(unittest.TestCase):
    def test_reads_all_fields_and_multiple_frame_ids(self):
        data = struct.pack(
            '>4shhllllhhhhh', b'\x80bcd', -10, 20, -1, 2, 5, 1, 256, 1, 2, 230, 231,
        )
        self.assertEqual(read_sprite_template(data), {
            'id': '\u00c4bcd',
            'horzPosition': -10,
            'vertPosition': 20,
            'moveDelay': -1,
            'moveDelayMult': 2,
            'celDelay': 5,
            'celDelayMult': 1,
            'visible': 256,
            'celIndex': 1,
            'celCount': 2,
            'cicnIDs': [230, 231],
        })

    def test_rejects_truncated_invalid_and_extra_data(self):
        header = struct.pack('>4shhllllhhh', b'test', 0, 0, -1, 1, 5, 1, 256, 1, 1)
        for data in (header[:4], header, header + b'\x00', header + b'\x00\x01\x00'):
            with self.subTest(data=data), self.assertRaises(ValueError):
                read_sprite_template(data)
        zero_cels = struct.pack('>4shhllllhhh', b'test', 0, 0, -1, 1, 5, 1, 256, 1, 0)
        with self.assertRaisesRegex(ValueError, 'cel count'):
            read_sprite_template(zero_cels)

    def test_reads_all_resources(self):
        resources = Path(__file__).resolve().parent
        sprites = read_resources(resources)
        self.assertEqual(len(sprites), 34)
        self.assertNotIn('00213', sprites)
        self.assertEqual(sprites['00205']['filename'], '00205_Pistenraupe_0')
        self.assertEqual(sprites['00227']['filename'], '00227_Klappen_0')
        self.assertEqual(sprites['00231']['filename'], '00231_Zaun_45_lang')
        for sprite in sprites.values():
            self.assertNotIn(' ', sprite['filename'])
            self.assertNotIn('__', sprite['filename'])
            self.assertFalse(sprite['filename'].endswith('_'))
        self.assertEqual(sprites['00205']['celDelay'], 5)
        self.assertEqual(sprites['00205']['celDelayMult'], 1)
        self.assertEqual(sprites['00205']['cicnIDs'], [230, 231, 232])
        self.assertEqual(sprites['00227']['celDelay'], 100)
        self.assertEqual(len(sprites['00201']['cicnIDs']), 1)
        self.assertEqual(sprites['00200']['celCount'], len(sprites['00200']['cicnIDs']))

    def test_reports_missing_and_duplicate_resources(self):
        with tempfile.TemporaryDirectory() as temporary:
            resources = Path(temporary)
            with self.assertRaisesRegex(ValueError, 'missing sprite resources'):
                read_resources(resources)
            (resources / '00200_one').touch()
            (resources / '00200_two').touch()
            with self.assertRaisesRegex(ValueError, 'duplicate sprite resource ID 00200'):
                read_resources(resources)


if __name__ == '__main__':
    unittest.main()
