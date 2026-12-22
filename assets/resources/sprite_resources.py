import re
import struct


HEADER = struct.Struct('>4shhllllhhh')
SPRITE_FILE = re.compile(r'^(002\d{2})_.+$')
EXPECTED_IDS = {f'{resource_id:05d}' for resource_id in range(200, 235)} - {'00213'}


def read_sprite_template(data):
    if len(data) < HEADER.size:
        raise ValueError(f'truncated sprite header: expected {HEADER.size} bytes')

    (sprite_id, horz, vert, move_delay, move_mult, cel_delay, cel_mult,
     visible, cel_index, cel_count) = HEADER.unpack_from(data)
    if cel_count <= 0:
        raise ValueError(f'invalid cel count: {cel_count}')
    expected_size = HEADER.size + cel_count * 2
    if len(data) != expected_size:
        raise ValueError(f'expected {expected_size} bytes for {cel_count} cels, got {len(data)}')

    return {
        'id': sprite_id.decode('mac_roman'),
        'horzPosition': horz,
        'vertPosition': vert,
        'moveDelay': move_delay,
        'moveDelayMult': move_mult,
        'celDelay': cel_delay,
        'celDelayMult': cel_mult,
        'visible': visible,
        'celIndex': cel_index,
        'celCount': cel_count,
        'cicnIDs': list(struct.unpack_from(f'>{cel_count}h', data, HEADER.size)),
    }


def read_resources(directory):
    files = {}
    for path in sorted(directory.iterdir()):
        match = SPRITE_FILE.fullmatch(path.name)
        if not path.is_file() or not match:
            continue
        resource_id = match.group(1)
        if resource_id in files:
            raise ValueError(f'duplicate sprite resource ID {resource_id}')
        files[resource_id] = path

    missing = EXPECTED_IDS - files.keys()
    unexpected = files.keys() - EXPECTED_IDS
    if missing:
        raise ValueError(f'missing sprite resources: {", ".join(sorted(missing))}')
    if unexpected:
        raise ValueError(f'unexpected sprite resources: {", ".join(sorted(unexpected))}')

    sprites = {}
    for resource_id, path in sorted(files.items()):
        try:
            sprite = read_sprite_template(path.read_bytes())
        except (OSError, ValueError) as error:
            raise ValueError(f'{path.name}: {error}') from error
        sprites[resource_id] = {'filename': path.name, **sprite}
    return sprites
