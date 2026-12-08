# SPDX-License-Identifier: Apache-2.0
# Added in NotchMuse's copy; not in upstream muse-gadget-macos (see gadget/README.md).
"""In-memory conversation with Muse and evidence that the link is actually live.

Nothing here is written to disk. The chat history disappears with the process.
"""
import asyncio
from collections import deque
import re
from copy import deepcopy
import threading
import time
from . import link

MAX_MESSAGES = 200
MAX_TEXT = 2000
MAX_EMOJI = 20
MAX_EMOJI_CHARS = 16
MAX_LINKS = 8
MAX_URL = 2048
MAX_DISPLAY = 500
RICH_FIELDS = ('presentations', 'widgets', 'resources')
HEALTHY_STREAM_S = 30
RESUBSCRIBE_MAX_S = 60
MAX_APPROVALS = 20
MAX_APPROVAL_TEXT = 300


def now_ms():
    return int(time.time() * 1000)


def _text(value):
    return value if isinstance(value, str) and value else None


# NotchMuse: 32, not 16, so activity codes such as waiting_for_subagents (21) are kept.
_CATEGORY = re.compile(r'^[a-z_]{1,32}$')
MAX_EVENT_KINDS = 64


_KEY = re.compile(r'^[a-z][a-z0-9_]{0,39}$')
# Card and widget items use camelCase field names (presentationId, displayText).
_CAMEL_KEY = re.compile(r'^[a-z][a-zA-Z0-9_]{0,39}$')


def _safe_shape(value, key=_KEY):
    """link.shape, with any key that is not a plain field name (an id, say) masked."""
    if isinstance(value, dict):
        return {(k if isinstance(k, str) and key.match(k) else '<key>'): _safe_shape(item, key) for k, item in value.items()}
    if isinstance(value, list):
        return [_safe_shape(value[0], key)] if value else []
    return value


def _approval(item):
    """One pending approval from approvals.snapshot, reduced to what the notch shows.

    The display fields follow the official app's own sample (card_title,
    permission_question.text, summary_title, reason, display_name). Text may
    hold an {assistant} placeholder; the page fills in the Muse's name.
    """
    if not isinstance(item, dict):
        return None
    approval_id = _text(item.get('approval_id'))
    if approval_id is None or len(approval_id) > 128:
        return None
    if item.get('status') not in (None, 'pending'):
        return None
    display = item.get('display') if isinstance(item.get('display'), dict) else {}
    question = display.get('permission_question') if isinstance(display.get('permission_question'), dict) else {}
    title = next((t for t in (_text(display.get('card_title')), _text(question.get('text')),
                              _text(display.get('summary_title')), _text(display.get('reason'))) if t), None)
    app = _text(display.get('display_name'))
    times = {key: item.get(key) for key in ('request_expires_at_ms', 'requested_at_ms')}
    times = {key: value if isinstance(value, int) and not isinstance(value, bool) and value > 0 else None
             for key, value in times.items()}
    return {'id': approval_id,
            'title': title[:MAX_APPROVAL_TEXT] if title else None,
            'app': app[:MAX_APPROVAL_TEXT] if app else None,
            'expires_at': times['request_expires_at_ms'],
            'requested_at': times['requested_at_ms']}


def _category(value):
    """A short lowercase label such as a channel name; anything else is dropped."""
    return value if isinstance(value, str) and _CATEGORY.match(value) else None


def _web_url(value):
    url = _text(value)
    return url if url and len(url) <= MAX_URL and url.startswith(('https://', 'http://')) else None


def _links(value):
    """The external_link presentations of a list, cut down to the official app's
    cached shape: {kind, data: {url}, displayText}. Other kinds are dropped.
    Without data.url, a fallback_text that is itself a web URL stands in."""
    out = []
    for item in value if isinstance(value, list) else ():
        if not isinstance(item, dict) or item.get('kind') != 'external_link':
            continue
        data = item.get('data') if isinstance(item.get('data'), dict) else {}
        url = (_text(data.get('url')) or _web_url(data.get('fallback_text'))
               or _web_url(item.get('fallback_text')) or _web_url(item.get('fallbackText')))
        if url is None or len(url) > MAX_URL:
            continue
        display = _text(item.get('displayText')) or _text(item.get('display_text')) or ''
        out.append({'kind': 'external_link', 'data': {'url': url}, 'displayText': display[:MAX_DISPLAY]})
    return out


def _message_id(value):
    return next((_text(value.get(key)) for key in ('message_id', 'messageId', 'id') if _text(value.get(key))), None)


class ChatLog:
    """Turns sent from this preview and Muse replies folded from /chat/subscribe events."""

    def __init__(self, device_id=None):
        self.lock = threading.RLock()
        self.device_id = device_id
        self._messages = deque(maxlen=MAX_MESSAGES)
        self._by_server = {}
        self._next = 1
        self.activity = ''
        self.pending_approvals = None
        # Pending approvals as shown in the notch (see _approval); [] until a snapshot arrives.
        self.approvals = []
        self.stats = {'events': 0, 'last_event_at': None, 'acks': 0, 'last_ack_at': None,
                      'subscribe': 'closed', 'subscribe_opened_at': None, 'session_started_at': None,
                      'sessions': 0, 'replies_for_this_mac': 0,
                      # Origin evidence: event names, labels and counts only, never text or ids.
                      'event_kinds': {}, 'event_shapes': {}, 'channels': {},
                      # Link cards and widgets: key/type shapes of the first non-empty
                      # list per event and field, and item kinds. Never text or URLs.
                      'rich_shapes': {}, 'presentation_kinds': {},
                      'messages_by_origin': {'this_mac': 0, 'other_device': 0, 'other_context': 0, 'no_context': 0}}
        self._origin = {}
        # Field sets of transcript messages whose shape is already in rich_shapes.
        self._transcript_fields = set()
        # Muse's emoji reactions by message id, from reactions.updated (full set
        # per message; an empty list means they were removed). Token-guarded /chat only.
        self._reactions = {}

    def _reaction(self, payload):
        message_id = _text(payload.get('message_id'))
        items = payload.get('reactions')
        if message_id is None or len(message_id) > 128 or not isinstance(items, list):
            return
        emoji = [item['emoji'] for item in items
                 if isinstance(item, dict) and _text(item.get('emoji')) and len(item['emoji']) <= MAX_EMOJI_CHARS]
        self._reactions.pop(message_id, None)
        self._reactions[message_id] = {'emoji': emoji[:MAX_EMOJI], 'at': now_ms()}
        while len(self._reactions) > MAX_MESSAGES:
            self._reactions.pop(next(iter(self._reactions)))

    def _add(self, **message):
        message.setdefault('at', now_ms())
        message['id'] = self._next
        self._next += 1
        self._messages.append(message)
        return message

    def add_user(self, text):
        with self.lock:
            return self._add(role='you', text=text, status='sending')['id']

    def mark(self, message_id, status):
        with self.lock:
            for message in self._messages:
                if message['id'] == message_id:
                    message['status'] = status
                    if status == 'sent':
                        self.stats['acks'] += 1
                        self.stats['last_ack_at'] = now_ms()
                    return

    def _muse(self, server_id, origin='no_context', channel=None):
        mine = origin == 'this_mac'
        message = self._by_server.get(server_id)
        if message is None or message not in self._messages:
            # server_id lets the notch app drop the same reply arriving again from
            # another history source. It stays on the token-guarded /chat route.
            message = self._add(role='muse', text='', status='streaming', mine=mine, server_id=server_id)
            if channel:
                message['channel'] = channel
            self._by_server[server_id] = message
            if len(self._by_server) > MAX_MESSAGES:
                self._by_server.pop(next(iter(self._by_server)))
            self.stats['messages_by_origin'][origin] += 1
            if mine:
                self.stats['replies_for_this_mac'] += 1
        elif mine and not message.get('mine'):
            # A card for this Mac whose owner message came without a device id.
            message['mine'] = True
        return message

    def _count_origin(self, name, context, server_id, payload):
        if context:
            if context.get('device_id'):
                origin = 'this_mac' if self.device_id and context.get('device_id') == self.device_id else 'other_device'
            else:
                origin = 'other_context'
            if server_id:
                self._origin[server_id] = origin
                if len(self._origin) > MAX_MESSAGES:
                    self._origin.pop(next(iter(self._origin)))
        else:
            origin = self._origin.get(server_id, 'no_context')
        kinds = self.stats['event_kinds']
        if name in kinds or len(kinds) < MAX_EVENT_KINDS:
            counts = kinds.setdefault(name, {'this_mac': 0, 'other_device': 0, 'other_context': 0, 'no_context': 0})
            counts[origin] += 1
            shapes = self.stats['event_shapes']
            # Keys and types only (link.shape), once per event name and origin.
            shapes.setdefault(f'{name} {origin}', _safe_shape(link.shape(payload)))
        channel = _category(context.get('originating_channel'))
        if channel:
            self.stats['channels'][channel] = self.stats['channels'].get(channel, 0) + 1
        return origin, channel

    def _record_rich(self, label, value):
        if not isinstance(value, list) or not value:
            return
        shapes = self.stats['rich_shapes']
        if label in shapes or len(shapes) < MAX_EVENT_KINDS:
            shapes.setdefault(label, _safe_shape(link.shape(value), _CAMEL_KEY))
        kinds = self.stats['presentation_kinds']
        for item in value:
            kind = _category(item.get('kind')) if isinstance(item, dict) else None
            if kind and (kind in kinds or len(kinds) < MAX_EVENT_KINDS):
                kinds[kind] = kinds.get(kind, 0) + 1

    def _attach_links(self, server_id, links, origin, channel, streaming):
        if server_id is None or not links:
            return
        known = self._by_server.get(server_id)
        message = self._muse(server_id, origin, channel)
        if known is None and not streaming:
            # A card that arrives as a message of its own has no text to wait for.
            message['status'] = 'done'
        kept = message.setdefault('presentations', [])
        for item in links:
            if len(kept) < MAX_LINKS and all(k['data']['url'] != item['data']['url'] for k in kept):
                kept.append(item)

    def _fold_rich(self, name, payload, server_id, origin, channel):
        """Link cards. The stream sends each card as its own delta.presentation
        event (seen 2026-12-03); a list on the reply or a message of its own in a
        finished turn's transcript is also taken. The shape of every non-empty
        list and of every new set of transcript-message fields is recorded (keys
        and types only)."""
        for field, value in payload.items():
            if isinstance(field, str) and _KEY.match(field):
                self._record_rich(f'{name} {field}', value)
        streaming = name in ('delta.message_start', 'delta.text_append')
        self._attach_links(server_id, _links(payload.get('presentations')), origin, channel, streaming)
        if name == 'delta.presentation':
            # One card per event, at the top level, keyed by its owner message's
            # message_id (the owner itself ends with an empty delta.message_done).
            self._record_rich(name, [payload])
            self._attach_links(server_id, _links([payload]), origin, channel, False)
        transcript = payload.get('transcript')
        items = transcript.get('messages') if isinstance(transcript, dict) else None
        for item in items if isinstance(items, list) else ():
            if not isinstance(item, dict):
                continue
            fields = frozenset(k for k in item if isinstance(k, str))
            if fields not in self._transcript_fields and len(self._transcript_fields) < MAX_EVENT_KINDS:
                self._transcript_fields.add(fields)
                shapes = self.stats['rich_shapes']
                if len(shapes) < MAX_EVENT_KINDS:
                    label = f'{name} transcript.messages#{len(self._transcript_fields)}'
                    shapes[label] = _safe_shape(link.shape(item), _CAMEL_KEY)
            for field, value in item.items():
                if isinstance(field, str) and _CAMEL_KEY.match(field):
                    self._record_rich(f'{name} transcript.messages.{field}', value)
            links = _links(item.get('presentations'))
            if links:
                self._attach_links(_message_id(item) or server_id, links, origin, channel, False)

    def apply(self, name, payload, _seq=None):
        """Fold one /chat/subscribe event. Unknown events only count as traffic."""
        with self.lock:
            self.stats['events'] += 1
            self.stats['last_event_at'] = now_ms()
            context = payload.get('chat_context') if isinstance(payload.get('chat_context'), dict) else {}
            server_id = _text(payload.get('message_id')) or _text(payload.get('id'))
            origin, channel = self._count_origin(name, context, server_id, payload)
            self._fold_rich(name, payload, server_id, origin, channel)
            if name == 'agent.status':
                self.activity = _text(payload.get('activity_text')) or _text(payload.get('activity_code')) or ''
                code = _category(payload.get('activity_code'))
                codes = self.stats.setdefault('activity_codes', {})
                if code and (code in codes or len(codes) < MAX_EVENT_KINDS):
                    codes[code] = codes.get(code, 0) + 1
                self.stats['last_activity_code'] = code
                return
            if name == 'reactions.updated':
                self._reaction(payload)
                return
            if name == 'approvals.snapshot':
                pending = payload.get('pending_approvals')
                self.pending_approvals = len(pending) if isinstance(pending, list) else None
                items = (_approval(item) for item in pending) if isinstance(pending, list) else ()
                self.approvals = [item for item in items if item][:MAX_APPROVALS]
                return
            if name not in ('delta.message_start', 'delta.text_append', 'delta.message_done', 'message.assistant'):
                return
            if server_id is None:
                return
            message = self._muse(server_id, origin, channel)
            if name == 'delta.text_append':
                chunk = _text(payload.get('text'))
                if chunk and len(message['text']) < MAX_TEXT * 4:
                    message['text'] += chunk
            elif name in ('delta.message_done', 'message.assistant'):
                full = _text(payload.get('display_text')) or _text(payload.get('content')) or _text(payload.get('text'))
                if full and len(full) >= len(message['text']):
                    message['text'] = full
                message['status'] = 'done'

    def snapshot(self):
        with self.lock:
            # A finished reply with no text and no links (a card's owner message
            # before its card) is not a bubble.
            messages = [m for m in self._messages
                        if not (m['role'] == 'muse' and m['status'] != 'streaming'
                                and not m['text'].strip() and not m.get('presentations'))]
            return {'messages': deepcopy(messages), 'reactions': deepcopy(self._reactions),
                    'activity': self.activity,
                    'pending_approvals': self.pending_approvals, 'approvals': deepcopy(self.approvals),
                    'stats': deepcopy(self.stats)}

    def link_stats(self):
        """Counters and times only; safe for the unauthenticated /state route."""
        with self.lock:
            return deepcopy(self.stats)


class LiveLink:
    """Owns per-session side streams and lets the preview thread send chat on the event loop."""

    def __init__(self, loop, chat, state):
        self.loop = loop
        self.chat = chat
        self.state = state
        self.session = None
        self._tasks = set()

    def _spawn(self, coroutine):
        task = self.loop.create_task(coroutine)
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)
        return task

    def attach(self, session):
        """Call on the event loop whenever a newly registered session appears."""
        self.session = session
        with self.chat.lock:
            self.chat.stats['sessions'] += 1
            self.chat.stats['session_started_at'] = now_ms()
        self._spawn(self._hold_subscription(session))
        self._spawn(self._identity(session))

    async def _hold_subscription(self, session):
        """Keep the reply stream open for as long as this session is current."""
        failures = 0
        while self.session is session:
            opened_at = time.monotonic()
            def opened(_status):
                with self.chat.lock:
                    self.chat.stats['subscribe'] = 'open'
                    self.chat.stats['subscribe_opened_at'] = now_ms()
            try:
                status = await link.subscribe(session, self.chat.apply, opened)
                result = 'ended' if status < 400 else f'refused {status}'
            except asyncio.CancelledError:
                raise
            except Exception:
                result = 'lost'
            with self.chat.lock:
                self.chat.stats['subscribe'] = result
                self.chat.stats['subscribe_reopens'] = self.chat.stats.get('subscribe_reopens', 0) + 1
            failures = 0 if time.monotonic() - opened_at > HEALTHY_STREAM_S else failures + 1
            await asyncio.sleep(min(RESUBSCRIBE_MAX_S, 2 ** failures))

    async def _identity(self, session):
        try:
            identity = await link.fetch_identity(session)
        except Exception:
            identity = None
        if not identity:
            self.state.set(muse_identity='unavailable')
            return
        name = identity.get('name')
        if isinstance(name, str) and 0 < len(name) <= 80:
            self.state.set(muse_name=name)
        avatar = identity.get('avatar') if isinstance(identity.get('avatar'), dict) else {}
        path = avatar.get('image_path')
        if not (isinstance(path, str) and avatar.get('image_exists')):
            self.state.set(muse_identity='no avatar file')
            return
        # The avatar file is private to the Muse VM. Try the device session
        # once; record only the HTTP status, never the path or body.
        try:
            status, _kind, _body = await link.fetch(session, '/' + path.lstrip('/'), 8 * 1024 * 1024)
        except Exception:
            status = 'error'
        self.state.set(muse_identity=f'avatar file {status}')

    def send(self, text):
        """Thread-safe: queue a chat turn; returns the local message id."""
        message_id = self.chat.add_user(text)
        asyncio.run_coroutine_threadsafe(self._send(message_id, text), self.loop)
        return message_id

    async def _send(self, message_id, text):
        session = self.session
        if session is None or session.registered_at is None:
            self.chat.mark(message_id, 'not connected')
            return
        try:
            result = await session.send_chat(text)
            self.chat.mark(message_id, 'sent' if result.get('ok') else 'refused')
        except Exception:
            self.chat.mark(message_id, 'failed')

    def connected(self):
        session = self.session
        return bool(session and session.registered_at)
