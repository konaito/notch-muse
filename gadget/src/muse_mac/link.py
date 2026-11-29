# SPDX-License-Identifier: Apache-2.0
# Added in NotchMuse's copy; not in upstream muse-gadget-macos (see gadget/README.md).
"""Reply stream and identity on an upstream LinkSession.

The pinned SDK sends chat (POST /chat/stream) but returns only the VM's
acknowledgement. The assistant reply arrives as NDJSON on a separate
long-lived POST /chat/subscribe stream, the shape the ESP32 firmware and
the Muse desktop companion read. The SDK has no public API for it, so this
module is the one place that touches LinkSession private attributes.
"""
import asyncio
import json
import uuid
from musegadget.noise import Header

SUBSCRIBE_PATH = '/chat/subscribe'
IDENTITY_PATH = '/identity'
APP_ID = 'musegadget'
MAX_LINE = 1024 * 1024
MAX_IDENTITY = 256 * 1024
REQUEST_TIMEOUT_S = 60
# Private LinkSession members used here; tests assert they still exist.
SESSION_MEMBERS = ('_transport', '_requests', '_send_frames')


class NdjsonDecoder:
    """Split bytes into JSON events; decode only whole lines so UTF-8 survives chunking."""

    def __init__(self):
        self._buf = bytearray()
        self._seq = 0

    def feed(self, data):
        self._buf += data
        events = []
        while True:
            newline = self._buf.find(b'\n')
            if newline < 0:
                break
            line = bytes(self._buf[:newline])
            del self._buf[:newline + 1]
            event = self._parse(line)
            if event:
                events.append(event)
        if len(self._buf) > MAX_LINE:
            self._buf.clear()
            raise ValueError('chat event exceeds size limit')
        return events

    def flush(self):
        line, self._buf = bytes(self._buf), bytearray()
        event = self._parse(line)
        return [event] if event else []

    def _parse(self, line):
        try:
            raw = json.loads(line.decode('utf-8', errors='replace'))
        except (json.JSONDecodeError, ValueError):
            return None
        if not isinstance(raw, dict) or raw.get('type') != 'event':
            return None
        name = raw.get('event')
        if not isinstance(name, str) or not name:
            return None
        seq = raw.get('seq')
        if isinstance(seq, (int, float)) and not isinstance(seq, bool):
            if 0 < seq <= self._seq:
                return None
            self._seq = int(seq)
        payload = raw.get('payload') if isinstance(raw.get('payload'), dict) else {}
        return {'event': name, 'seq': seq if isinstance(seq, int) else None, 'payload': payload}


class _StreamRequest:
    """Stands in for the SDK's _Request; delivers chunks as they arrive."""

    def __init__(self, loop, on_chunk, meta=None):
        self.done = loop.create_future()
        self.status = 0
        self._on_chunk = on_chunk
        self._meta = meta if meta is not None else {}

    def on_frame(self, frame):
        if self.done.done():
            return
        if frame.kind == 'reset':
            self.done.set_exception(ConnectionError('stream reset'))
            return
        if frame.kind == 'response':
            self.status = frame.value.status
            for header in frame.value.headers or ():
                self._meta[str(header.key).lower()] = str(header.value)
            data, ended = frame.value.body, frame.value.end_body
        else:
            data, ended = frame.value.data, frame.value.end_body
        try:
            self._on_chunk(self.status, bytes(data or b''), ended)
        except Exception as exc:
            self.done.set_exception(exc)
            return
        if ended:
            self.done.set_result(self.status)


def _headers(accept=None):
    headers = [Header('Content-Type', 'application/json'),
               Header('x-request-id', str(uuid.uuid4())),
               Header('x-app-id', APP_ID)]
    if accept:
        headers.insert(1, Header('Accept', accept))
    return headers


async def subscribe(session, on_event, on_status=lambda status: None):
    """Hold /chat/subscribe open until it ends; call on_event(name, payload) per event.

    Returns the final HTTP status. Raises on reset or connection loss.
    """
    loop = asyncio.get_running_loop()
    decoder = NdjsonDecoder()

    def on_chunk(status, data, ended):
        if status >= 400:
            return
        for event in decoder.feed(data):
            on_event(event['event'], event['payload'], event['seq'])
        if ended:
            for event in decoder.flush():
                on_event(event['event'], event['payload'], event['seq'])

    encrypted = session._transport.encrypt_http_request(
        'POST', SUBSCRIBE_PATH, b'{}', headers=_headers('application/x-ndjson'))
    request = _StreamRequest(loop, on_chunk)
    session._requests[encrypted.stream_id] = request
    try:
        await session._send_frames(encrypted.frames)
        on_status('open')
        return await request.done
    finally:
        session._requests.pop(encrypted.stream_id, None)


async def fetch(session, path, limit):
    """GET a daemon path on the encrypted session; return (status, content_type, body)."""
    loop = asyncio.get_running_loop()
    chunks = []
    meta = {}

    def on_chunk(_status, data, _ended):
        chunks.append(data)
        if sum(map(len, chunks)) > limit:
            raise ValueError('response too large')

    encrypted = session._transport.encrypt_http_request('GET', path, headers=_headers())
    request = _StreamRequest(loop, on_chunk, meta)
    session._requests[encrypted.stream_id] = request
    try:
        await session._send_frames(encrypted.frames)
        status = await asyncio.wait_for(request.done, REQUEST_TIMEOUT_S)
    finally:
        session._requests.pop(encrypted.stream_id, None)
    return status, meta.get('content-type', ''), b''.join(chunks)


async def fetch_identity(session):
    """GET /identity; return the decoded `result` mapping or None."""
    status, _kind, body = await fetch(session, IDENTITY_PATH, MAX_IDENTITY)
    if status != 200:
        return None
    try:
        decoded = json.loads(body)
    except (json.JSONDecodeError, ValueError):
        return None
    result = decoded.get('result') if isinstance(decoded, dict) else None
    return result if isinstance(result, dict) else None


def shape(value, depth=0):
    """Describe a JSON value by keys and types only, for diagnostics without content."""
    if isinstance(value, dict) and depth < 3:
        return {key: shape(item, depth + 1) for key, item in value.items()}
    if isinstance(value, list):
        return [shape(value[0], depth + 1)] if value else []
    if isinstance(value, str):
        return f'str[{len(value)}]'
    return type(value).__name__


def latency(session):
    """Round-trip time of the last WebSocket keepalive ping, in seconds, if known."""
    value = getattr(getattr(session, '_ws', None), 'latency', None)
    return value if isinstance(value, (int, float)) and value > 0 else None
