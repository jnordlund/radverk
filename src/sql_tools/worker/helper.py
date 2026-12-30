#!/usr/bin/env python3
import json, os, sys, time
assert sys.argv[1:] == ['worker']
events = open(__file__ + '.events', 'a', buffering=1)
print(os.getpid(), file=events)
src, dst = sys.stdin.buffer, sys.stdout.buffer
while True:
    header = src.read(4)
    if not header:
        print('EOF', file=events)
        break
    request = json.loads(src.read(int.from_bytes(header, 'big')))
    action = request['sql']
    if action == 'crash': sys.exit(1)
    if action == 'stall': time.sleep(60)
    if action == 'oversized':
        dst.write(b'\xff' * 4)
        dst.flush()
        continue
    data = {'diagnostics': [], 'statement': {'start': 0, 'end': 1},
            'format': {'formatted': 'X', 'cursor': 0},
            'styled': {'formatted': 'X', 'cursor': 0}}[request['operation']]
    if action == 'mismatch':
        data['style'] = dict(request['style'], lower=True)
    reply = dict(id=request['id'], status=0, data=data)
    if action == 'stale': reply['id'] -= 1
    if action == 'wrong': reply['data'] = []
    body = b'?' if action == 'invalid' else json.dumps(reply).encode()
    dst.write(len(body).to_bytes(4, 'big') + body)
    dst.flush()
