import json
import struct
from pathlib import Path

from constant import FRAMES_PER_SECOND, KEY_TO_SPRITE_MAP, ID_TO_KEY_MAP
from sprite_resources import read_resources

MOVEMENT_TICKS_PER_SECOND = 60

# Maps legacy cicn IDs to atlas-local frame IDs in the Phaser prototype.
ANIMATION_FRAMES = {
    '00205': ('snow_groomer', {230: 0, 231: 1, 232: 2}),
    '00214': ('snow_groomer', {320: 5, 321: 4, 322: 3}),
    '00227': ('obstacles', {360: 4, 361: 5}),
}


def add_animations(level, sprites):
    for resource_id, sprite in sprites.items():
        delay = sprite['celDelay']
        if delay < 0:
            continue
        if resource_id not in ANIMATION_FRAMES:
            raise ValueError(f'{resource_id}: unmapped automatic sprite animation')
        if delay == 0 or sprite['celDelayMult'] != 1:
            raise ValueError(f'{resource_id}: unsupported cel delay or multiplier')
        duration, remainder = divmod(delay * 1000, FRAMES_PER_SECOND)
        if duration <= 0 or remainder:
            raise ValueError(f'{resource_id}: frame duration must be a positive whole millisecond')

        tileset_name, frame_map = ANIMATION_FRAMES[resource_id]
        cels = sprite['cicnIDs']
        if (len(cels) != sprite['celCount'] or len(cels) != len(frame_map)
                or set(cels) != set(frame_map)):
            raise ValueError(f'{resource_id}: cel IDs do not match the atlas mapping')
        index = sprite['celIndex']
        if not 1 <= index <= len(cels):
            raise ValueError(f'{resource_id}: invalid starting cel index {index}')

        matches = [tileset for tileset in level['tilesets'] if tileset['name'] == tileset_name]
        if len(matches) != 1:
            raise ValueError(f'{resource_id}: expected one {tileset_name} tileset')
        tileset = matches[0]
        sprite_gid = KEY_TO_SPRITE_MAP[ID_TO_KEY_MAP[int(resource_id)]]['gid']
        tile_id = sprite_gid - tileset['firstgid']
        frame_ids = [frame_map[cel] for cel in cels[index - 1:] + cels[:index - 1]]
        if any(not 0 <= frame < tileset['tilecount'] for frame in [tile_id, *frame_ids]):
            raise ValueError(f'{resource_id}: object GID or animation frame outside tileset')

        tiles = tileset.setdefault('tiles', [])
        matching_tiles = [tile for tile in tiles if tile['id'] == tile_id]
        if len(matching_tiles) > 1:
            raise ValueError(f'{resource_id}: duplicate tile definition {tile_id}')
        if matching_tiles:
            tile = matching_tiles[0]
        else:
            tile = {'id': tile_id}
            tiles.append(tile)
        if 'animation' in tile:
            raise ValueError(f'{resource_id}: tile {tile_id} already has an animation')
        tile['animation'] = [
            {'tileid': frame, 'duration': duration} for frame in frame_ids
        ]

def readShort(stream):
    v, = struct.unpack('>h', stream.read(2))
    return v

def readFixedSprite(stream):
    data = {
        'objectPosX': readShort(stream),
        'objectPosY': readShort(stream),
        'spriteID': readShort(stream),
        'spriteCount': readShort(stream),
        'deltaX': readShort(stream),
        'deltaY': readShort(stream)
    }
    return data

def readMoveSprite(stream):
    data = {
        'objectPosX': readShort(stream),
        'objectPosY': readShort(stream),
        'spriteID': readShort(stream),
        'moveX': readShort(stream),
        'moveY': readShort(stream),
        'moveDelay': readShort(stream),
        'moveDelayMult': readShort(stream),
        'baseX': readShort(stream),
        'baseY': readShort(stream),
        'spriteCount': readShort(stream),
        'deltaX': readShort(stream),
        'deltaY': readShort(stream)
    }
    return data

def readBonusSprite(stream):
    data = {
        'objectPosX': readShort(stream),
        'objectPosY': readShort(stream),
        'spriteID': readShort(stream),
        'spriteCount': readShort(stream),
        'deltaX': readShort(stream),
        'deltaY': readShort(stream),
        'lives': readShort(stream),
        'score': readShort(stream),
        'xLScore': readShort(stream)
    }
    return data

def readLevel(stream):
    fixedSpriteCount = readShort(stream)
    fixedSprites = []
    for i in range(fixedSpriteCount):
        fixedSprites.append(readFixedSprite(stream))

    moveSpriteCount = readShort(stream)
    moveSprites = []
    for i in range(moveSpriteCount):
        moveSprites.append(readMoveSprite(stream))

    bonusSpriteCount = readShort(stream)
    bonusSprites = []
    for i in range(bonusSpriteCount):
        bonusSprites.append(readBonusSprite(stream))

    return {
        'fixedSprites': fixedSprites,
        'moveSprites': moveSprites,
        'bonusSprites': bonusSprites,
    }

def convertFixedSprite(sprite):
    properties = KEY_TO_SPRITE_MAP[ID_TO_KEY_MAP[sprite['spriteID']]]
    newSprite = []
    newSprite = {
        'gid': properties['gid'],
        'name': properties['name'],
        'rotation': 0,
        'visible': True,
        'width': properties['width'],
        'height':  properties['height']
    }
    return newSprite

def convertMoveSprite(sprite):
    newSprite = convertFixedSprite(sprite)
    length = max(abs(sprite['moveX']), abs(sprite['moveY']))
    delay = sprite['moveDelay']
    delayMult = sprite['moveDelayMult']
    if length and delay > 0 and delayMult > 0:
        speed = MOVEMENT_TICKS_PER_SECOND * min(delayMult, delay) / delay
        velocityX = sprite['moveX'] * speed / length
        velocityY = sprite['moveY'] * speed / length
    else:
        velocityX = velocityY = 0.0
    newSprite['properties'] = [
        {'name': 'body.velocity.x', 'type': 'float', 'value': velocityX},
        {'name': 'body.velocity.y', 'type': 'float', 'value': velocityY},
    ]
    return newSprite

def convertBonusSprite(sprite):
    def convert_key(key):
        if key == 'xLScore':
            return 'acceleration'
        else:
            return key
        
    newSprite = convertFixedSprite(sprite)
    newSprite['properties'] = [
        {'name': convert_key(key), 'type': 'int', 'value': sprite[key]}
        for key in ('lives', 'score', 'xLScore')
    ]
    return newSprite

def replicateSprite(sprite, newSprite):
    properties = KEY_TO_SPRITE_MAP[ID_TO_KEY_MAP[sprite['spriteID']]]
    count = sprite['spriteCount']
    x = sprite['objectPosX']
    y = sprite['objectPosY'] + properties['height']
    deltaX = sprite['deltaX']
    deltaY = sprite['deltaY']
    newSprites = []
    for i in range(count):
        copy = newSprite.copy()
        copy['x'] = x
        copy['y'] = y
        x += deltaX
        y += deltaY
        newSprites.append(copy)
    return newSprites

def convertLevel(level):
    sprites = []
    for sprite in level['fixedSprites']:
        newSprite = convertFixedSprite(sprite)
        sprites += replicateSprite(sprite, newSprite)

    for sprite in level['moveSprites']:
        newSprite = convertMoveSprite(sprite)
        sprites += replicateSprite(sprite, newSprite)

    for sprite in level['bonusSprites']:
        newSprite = convertBonusSprite(sprite)
        sprites += replicateSprite(sprite, newSprite)

    index  = 2
    for newSprite in sprites:
        newSprite['id'] = index
        index += 1
    return sprites

def main():
    resources = Path(__file__).resolve().parent
    sprites = read_resources(resources)
    with (resources / 'level_template.json').open(encoding='utf-8') as stream:
        template = json.load(stream)
    add_animations(template, sprites)

    for levelID in range(1000, 1019):
        with (resources / f'{levelID:05d}').open('rb') as stream:
            objects = convertLevel(readLevel(stream))

        # add a finish to the converted levels
        objects.append({
            "gid": 21,
            "height": 128,
            "id": len(objects) + 2,
            "name": "finish",
            "opacity": 1,
            "rotation": 0,
            "type": "",
            "visible":  True,
            "width": 64,
            "x": 529,
            "y": 433
            })

        # add a player to the imported levels
        objects.append( {
            "gid": 47,
            "height": 64,
            "id": len(objects) + 2,
            "name": "player",
            "opacity": 1,
            "rotation": 0,
            "type": "",
            "visible":  True,
            "width": 35,
            "x": 50,
            "y": 84
            })
        
        template['layers'][1]['objects'] = objects
        template['nextobjectid'] = len(objects) + 2

        output = resources.parent / f'level_{levelID - 999}.json'
        with output.open('w', encoding='utf-8') as stream:
            json.dump(template, stream, indent=2)


if __name__ == '__main__':
    main()
