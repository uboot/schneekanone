import io
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from convert_level import convertLevel, convertMoveSprite, readLevel


class LevelConversionTests(unittest.TestCase):
    def test_reads_stream_and_exports_bonus_rewards_for_each_copy(self):
        data = (
            struct.pack('>h', 0)
            + struct.pack('>h', 0)
            + struct.pack('>h9h', 1, 10, 20, 234, 2, 5, -3, 1, 100, 25)
        )
        objects = convertLevel(readLevel(io.BytesIO(data)))

        self.assertEqual([(obj['x'], obj['y']) for obj in objects],
                         [(10, 52), (15, 49)])
        for obj in objects:
            self.assertEqual(obj['properties'],
                             {'lives': 1, 'score': 100, 'xLScore': 25})
            self.assertEqual(obj['propertytypes'],
                             {'lives': 'int', 'score': 'int', 'xLScore': 'int'})

    def test_movement_preserves_negative_direction_and_fraction(self):
        sprite = {
            'spriteID': 205, 'moveX': -3, 'moveY': -2,
            'moveDelay': 2, 'moveDelayMult': 1,
        }
        properties = convertMoveSprite(sprite)['properties']
        self.assertEqual(properties['body.velocity.x'], -5.0)
        self.assertAlmostEqual(properties['body.velocity.y'], -10 / 3)

    def test_stationary_and_disabled_movement(self):
        for x, y, delay, multiplier in [(0, 0, 1, 1), (2, 0, 0, 1),
                                        (0, 2, -1, 1), (0, 2, 1, 0)]:
            with self.subTest(x=x, y=y, delay=delay, multiplier=multiplier):
                sprite = {
                    'spriteID': 205, 'moveX': x, 'moveY': y,
                    'moveDelay': delay, 'moveDelayMult': multiplier,
                }
                properties = convertMoveSprite(sprite)['properties']
                self.assertEqual(properties, {
                    'body.velocity.x': 0.0, 'body.velocity.y': 0.0,
                })

    def test_movement_does_not_exceed_one_step_per_tick(self):
        sprite = {
            'spriteID': 205, 'moveX': 0, 'moveY': 2,
            'moveDelay': 2, 'moveDelayMult': 3,
        }
        properties = convertMoveSprite(sprite)['properties']
        self.assertEqual(properties['body.velocity.y'], 10.0)

    def test_exports_all_levels_from_another_working_directory(self):
        source = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            resources = root / 'assets' / 'resources'
            resources.mkdir(parents=True)
            for name in ('convert_level.py', 'constant.py', 'level_template.json'):
                shutil.copyfile(source / name, resources / name)
            for levelID in range(1000, 1019):
                name = f'{levelID:05d}'
                shutil.copyfile(source / name, resources / name)

            subprocess.run(
                [sys.executable, str(resources / 'convert_level.py')],
                cwd=root, check=True,
            )

            outputs = list((root / 'assets').glob('level_*.json'))
            self.assertEqual(len(outputs), 19)
            for levelID in range(1000, 1019):
                with self.subTest(level=levelID):
                    with (source / f'{levelID:05d}').open('rb') as stream:
                        original = readLevel(stream)
                    output = root / 'assets' / f'level_{levelID - 999}.json'
                    with output.open(encoding='utf-8') as stream:
                        level = json.load(stream)
                    objects = level['layers'][1]['objects']
                    expectedCount = sum(
                        sprite['spriteCount']
                        for group in original.values()
                        for sprite in group
                    )
                    self.assertEqual(len(objects), expectedCount)
                    self.assertEqual(level['nextobjectid'], expectedCount + 2)
                    bonusStart = sum(
                        sprite['spriteCount']
                        for group in (original['fixedSprites'], original['moveSprites'])
                        for sprite in group
                    )
                    for sprite in original['bonusSprites']:
                        for obj in objects[bonusStart:bonusStart + sprite['spriteCount']]:
                            self.assertEqual(obj['properties'], {
                                key: sprite[key] for key in ('lives', 'score', 'xLScore')
                            })
                            self.assertEqual(obj['propertytypes'], {
                                key: 'int' for key in ('lives', 'score', 'xLScore')
                            })
                        bonusStart += sprite['spriteCount']


if __name__ == '__main__':
    unittest.main()
