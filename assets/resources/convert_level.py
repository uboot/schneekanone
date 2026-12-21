import json
import struct
from pathlib import Path

from constant import FRAMES_PER_SECOND, KEY_TO_SPRITE_MAP, ID_TO_KEY_MAP

def readShort(stream):
    v, = struct.unpack('>h', stream.read(2))
    return v

def readLong(stream):
    v, = struct.unpack('>l', stream.read(4))
    return v

def readOSType(stream):
    data = []
    for i in range(4):
        data += struct.unpack('c', stream.read(1))
    return ''.join(data)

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

def readSpriteTemplate(stream):
    data = {
        'id': readOSType(stream),
        'horzPosition': readShort(stream),
        'vertPosition': readShort(stream),
        'moveDelay': readLong(stream),
        'moveDelayMult': readLong(stream),
        'celDelay': readLong(stream),
        'celDelayMult': readLong(stream),
        'visible': readShort(stream),
        'celIndex': readShort(stream),
        'celCount': readShort(stream),
        'cicnIDs': readShort(stream)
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
        speed = FRAMES_PER_SECOND * min(delayMult, delay) / delay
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
    newSprite = convertFixedSprite(sprite)
    newSprite['properties'] = [
        {'name': key, 'type': 'int', 'value': sprite[key]}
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
    for levelID in range(1000, 1019):
        with (resources / f'{levelID:05d}').open('rb') as stream:
            objects = convertLevel(readLevel(stream))

        # add a finish to the converted levels
        objects.append({
            "gid": 21,
            "height": 128,
            "id": 13,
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
            "id": 14,
            "name": "player",
            "opacity": 1,
            "rotation": 0,
            "type": "",
            "visible":  True,
            "width": 35,
            "x": 50,
            "y": 84
            })
        
        with (resources / 'level_template.json').open(encoding='utf-8') as stream:
            level = json.load(stream)

        level['layers'][1]['objects'] = objects
        level['nextobjectid'] = len(objects) + 2

        output = resources.parent / f'level_{levelID - 999}.json'
        with output.open('w', encoding='utf-8') as stream:
            json.dump(level, stream, indent=2)


if __name__ == '__main__':
    main()
