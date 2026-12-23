import io
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from convert_level import (
    add_animations,
    convertBonusSprite,
    convertLevel,
    convertMoveSprite,
    readLevel,
)
from sprite_resources import read_resources


class LevelConversionTests(unittest.TestCase):
    def test_animation_rejects_unsupported_or_unmapped_templates(self):
        source = Path(__file__).resolve().parent
        sprites = read_resources(source)
        with (source / 'level_template.json').open(encoding='utf-8') as stream:
            template = json.load(stream)
        for field, value, message in (
            ('celDelayMult', 2, 'unsupported'),
            ('celDelay', 0, 'unsupported'),
            ('cicnIDs', [230, 231, 999], 'cel IDs'),
            ('celIndex', 4, 'starting cel index'),
        ):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, message):
                add_animations(template, {'00205': {**sprites['00205'], field: value}})
        with self.assertRaisesRegex(ValueError, 'unmapped automatic'):
            add_animations(template, {'00206': {**sprites['00206'], 'celDelay': 1}})

    def test_animation_uses_starting_cel_and_validates_tileset_bounds(self):
        source = Path(__file__).resolve().parent
        sprite = read_resources(source)['00214']
        with (source / 'level_template.json').open(encoding='utf-8') as stream:
            template = json.load(stream)
        add_animations(template, {'00214': {**sprite, 'celIndex': 2}})
        tileset = next(t for t in template['tilesets'] if t['name'] == 'snow_groomer')
        self.assertEqual(tileset['tiles'][0]['id'], 3)
        self.assertEqual([frame['tileid'] for frame in tileset['tiles'][0]['animation']],
                         [4, 3, 5])
        tileset['tilecount'] = 5
        with self.assertRaisesRegex(ValueError, 'outside tileset'):
            add_animations(template, {'00214': sprite})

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
            self.assertEqual(obj['properties'], [
                {'name': 'life', 'type': 'int', 'value': 1},
                {'name': 'score', 'type': 'int', 'value': 100},
                {'name': 'xlrt', 'type': 'int', 'value': 25},
            ])
            self.assertNotIn('propertytypes', obj)

    def test_bonus_export_omits_zero_valued_properties(self):
        sprite = {'spriteID': 234, 'lives': 0, 'score': 100, 'xLScore': 0}
        self.assertEqual(convertBonusSprite(sprite)['properties'], [
            {'name': 'score', 'type': 'int', 'value': 100},
        ])

        sprite = {'spriteID': 234, 'lives': 0, 'score': 0, 'xLScore': 0}
        self.assertEqual(convertBonusSprite(sprite)['properties'], [])

    def test_movement_preserves_negative_direction_and_fraction(self):
        sprite = {
            'spriteID': 205, 'moveX': -3, 'moveY': -2,
            'moveDelay': 7, 'moveDelayMult': 1,
        }
        properties = convertMoveSprite(sprite)['properties']
        self.assertEqual(properties[0]['name'], 'vx')
        self.assertEqual(properties[0]['type'], 'float')
        self.assertAlmostEqual(properties[0]['value'], -60 / 7)
        self.assertEqual(properties[1]['name'], 'vy')
        self.assertEqual(properties[1]['type'], 'float')
        self.assertAlmostEqual(properties[1]['value'], -40 / 7)

    def test_stationary_and_disabled_movement(self):
        for x, y, delay, multiplier in [(0, 0, 1, 1), (2, 0, 0, 1),
                                        (0, 2, -1, 1), (0, 2, 1, 0)]:
            with self.subTest(x=x, y=y, delay=delay, multiplier=multiplier):
                sprite = {
                    'spriteID': 205, 'moveX': x, 'moveY': y,
                    'moveDelay': delay, 'moveDelayMult': multiplier,
                }
                properties = convertMoveSprite(sprite)['properties']
                self.assertEqual(properties, [
                    {'name': 'vx', 'type': 'float', 'value': 0.0},
                    {'name': 'vy', 'type': 'float', 'value': 0.0},
                ])

    def test_movement_does_not_exceed_one_step_per_tick(self):
        sprite = {
            'spriteID': 205, 'moveX': 0, 'moveY': 2,
            'moveDelay': 2, 'moveDelayMult': 3,
        }
        properties = convertMoveSprite(sprite)['properties']
        self.assertEqual(properties[1]['value'], 60.0)

    def test_exported_level_velocities_use_original_movement_tick_rate(self):
        source = Path(__file__).resolve().parent
        for level_id, expected in ((1000, (-20.0, 20.0)),
                                   (1001, (-60.0, -40.0)),
                                   (1005, (-30.0, -20.0))):
            with self.subTest(level=level_id):
                with (source / f'{level_id:05d}').open('rb') as stream:
                    sprite = readLevel(stream)['moveSprites'][0]
                properties = convertMoveSprite(sprite)['properties']
                self.assertEqual(tuple(prop['value'] for prop in properties), expected)
                with (source.parent / f'level_{level_id - 999}.json').open(encoding='utf-8') as stream:
                    level = json.load(stream)
                exported = next(
                    obj for obj in level['layers'][1]['objects']
                    if any(prop['name'] == 'vx'
                           for prop in obj.get('properties', []))
                )
                self.assertEqual(exported['properties'], properties)

    def test_exports_all_levels_from_another_working_directory(self):
        source = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            resources = root / 'assets' / 'resources'
            resources.mkdir(parents=True)
            for name in ('convert_level.py', 'constant.py', 'level_template.json',
                         'sprite_resources.py'):
                shutil.copyfile(source / name, resources / name)
            for sprite in read_resources(source).values():
                shutil.copyfile(source / sprite['filename'], resources / sprite['filename'])
            for levelID in range(1000, 1019):
                name = f'{levelID:05d}'
                shutil.copyfile(source / name, resources / name)

            subprocess.run(
                [sys.executable, str(resources / 'convert_level.py')],
                cwd=root, check=True,
            )

            outputs = list((root / 'assets').glob('level_*.json'))
            self.assertEqual(len(outputs), 19)
            first_export = {output.name: output.read_bytes() for output in outputs}
            subprocess.run(
                [sys.executable, str(resources / 'convert_level.py')],
                cwd=root, check=True,
            )
            self.assertEqual(first_export, {output.name: output.read_bytes() for output in outputs})
            for levelID in range(1000, 1019):
                with self.subTest(level=levelID):
                    with (source / f'{levelID:05d}').open('rb') as stream:
                        original = readLevel(stream)
                    output = root / 'assets' / f'level_{levelID - 999}.json'
                    with output.open(encoding='utf-8') as stream:
                        level = json.load(stream)
                    tilesets = {tileset['name']: tileset for tileset in level['tilesets']}
                    background = tilesets['background']
                    self.assertEqual(
                        (background['columns'], background['imagewidth'],
                         background['imageheight'], background['tilecount']),
                        (1, 640, 480, 1),
                    )
                    self.assertEqual(tilesets['fence']['tilecount'], 15)
                    self.assertEqual(tilesets['snow_groomer']['tiles'], [
                        {'id': 0, 'animation': [
                            {'tileid': frame, 'duration': 500} for frame in (0, 1, 2)
                        ]},
                        {'id': 3, 'animation': [
                            {'tileid': frame, 'duration': 500} for frame in (5, 4, 3)
                        ]},
                    ])
                    self.assertEqual(tilesets['obstacles']['tiles'], [
                        {'id': 4, 'animation': [
                            {'tileid': frame, 'duration': 10000} for frame in (4, 5)
                        ]},
                    ])
                    self.assertNotIn('tiles', tilesets['player'])
                    objects = level['layers'][1]['objects']
                    expectedCount = sum(
                        sprite['spriteCount']
                        for group in original.values()
                        for sprite in group
                    )
                    self.assertEqual(len(objects), expectedCount + 2)
                    self.assertEqual(level['nextobjectid'], expectedCount + 4)
                    all_objects = [obj for layer in level['layers'] for obj in layer['objects']]
                    ids = [obj['id'] for obj in all_objects]
                    self.assertEqual(len(ids), len(set(ids)))
                    self.assertEqual(level['nextobjectid'], max(ids) + 1)
                    for obj in objects:
                        self.assertNotIn('propertytypes', obj)
                        if 'properties' in obj:
                            self.assertIsInstance(obj['properties'], list)
                            for prop in obj['properties']:
                                self.assertEqual(set(prop), {'name', 'type', 'value'})
                                if prop['name'] in ('vx', 'vy'):
                                    self.assertEqual(prop['type'], 'float')
                                    self.assertIsInstance(prop['value'], float)
                    bonusStart = sum(
                        sprite['spriteCount']
                        for group in (original['fixedSprites'], original['moveSprites'])
                        for sprite in group
                    )
                    for sprite in original['bonusSprites']:
                        for obj in objects[bonusStart:bonusStart + sprite['spriteCount']]:
                            self.assertEqual(obj['properties'], [
                                {
                                    'name': name,
                                    'type': 'int',
                                    'value': sprite[key]
                                }
                                for key, name in (
                                    ('lives', 'life'),
                                    ('score', 'score'),
                                    ('xLScore', 'xlrt'),
                                )
                                if sprite[key] != 0
                            ])
                        bonusStart += sprite['spriteCount']


if __name__ == '__main__':
    unittest.main()
