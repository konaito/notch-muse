# SPDX-License-Identifier: Apache-2.0
# Added in NotchMuse's copy; not in upstream muse-gadget-macos (see gadget/README.md).
import asyncio
import base64
from copy import deepcopy
from pathlib import Path
import inspect
import io
import json
import threading
import urllib.error
import urllib.request
from types import SimpleNamespace
from unittest.mock import Mock
import pytest
from PIL import Image
from musegadget.link_client import LinkSession
from muse_mac import link
from muse_mac.commands import COMMANDS, DisplayExecutor, DisplayState
from muse_mac.host import serve_preview
from muse_mac.live import ChatLog, LiveLink


def event(seq, name, **payload):
    return (json.dumps({'type': 'event', 'seq': seq, 'event': name, 'payload': payload}, ensure_ascii=False) + '\n').encode()


def test_ndjson_keeps_split_utf8_and_skips_replays_and_acks():
    decoder = link.NdjsonDecoder()
    data = event(5, 'delta.text_append', message_id='m', text='こんにちは')
    cut = data.index('こ'.encode()) + 1  # split inside a multi-byte character
    assert decoder.feed(data[:cut]) == []
    [first] = decoder.feed(data[cut:])
    assert first['payload']['text'] == 'こんにちは'
    assert decoder.feed(data) == []  # same seq replayed
    assert decoder.feed(b'{"type":"ack"}\nnot json\n') == []


def test_chat_log_folds_reply_events_and_marks_this_mac():
    chat = ChatLog(device_id='node-1')
    context = {'device_id': 'node-1'}
    chat.apply('agent.status', {'activity_text': 'Thinking'})
    chat.apply('delta.message_start', {'message_id': 'm1', 'chat_context': context})
    chat.apply('delta.text_append', {'message_id': 'm1', 'text': 'Hel'})
    chat.apply('delta.text_append', {'message_id': 'm1', 'text': 'lo'})
    chat.apply('delta.message_done', {'message_id': 'm1', 'chat_context': context})
    chat.apply('approvals.snapshot', {'pending_approvals': [{}, {}]})
    chat.apply('model_lock.updated', {'locked': False})
    snapshot = chat.snapshot()
    [reply] = snapshot['messages']
    assert (reply['role'], reply['text'], reply['status'], reply['mine']) == ('muse', 'Hello', 'done', True)
    assert reply['server_id'] == 'm1'
    assert 'm1' not in json.dumps(chat.link_stats())
    assert snapshot['activity'] == 'Thinking'
    chat.apply('agent.status', {'activity_code': 'idle', 'activity_text': 'Ready now'})
    assert chat.link_stats()['activity_codes'] == {'idle': 1}
    assert chat.link_stats()['last_activity_code'] == 'idle'
    chat.apply('agent.status', {'activity_text': 'Thinking'})
    assert snapshot['pending_approvals'] == 2
    assert snapshot['stats']['events'] == 7
    assert snapshot['stats']['replies_for_this_mac'] == 1
    sent = chat.add_user('hi')
    chat.mark(sent, 'sent')
    assert chat.snapshot()['stats']['acks'] == 1
    assert 'messages' not in chat.link_stats()


def test_sdk_private_members_used_by_link_still_exist():
    session = LinkSession(noise_host='hatch.metaaivm.com', vm_id='vm', vm_auth_token='synthetic',
                          device=Mock(), run_command=lambda *_: {})
    assert isinstance(session._requests, dict)
    assert inspect.iscoroutinefunction(session._send_frames)
    run = inspect.getsource(LinkSession.run)
    assert 'self._transport =' in run and 'self._ws = ws' in run
    assert 'self._requests.get(frame.stream_id' in inspect.getsource(LinkSession._read_loop)


def frame(kind, data=b'', ended=False, status=200, headers=()):
    if kind == 'response':
        return SimpleNamespace(kind=kind, value=SimpleNamespace(status=status, headers=list(headers), body=data, end_body=ended))
    return SimpleNamespace(kind=kind, value=SimpleNamespace(data=data, end_body=ended))


def fake_session(script):
    """A session whose frames are delivered by `script(request)` after sending."""
    session = SimpleNamespace(_requests={})
    session._transport = SimpleNamespace(encrypt_http_request=lambda method, path, body=b'', headers=None:
                                         SimpleNamespace(stream_id=7, frames=[(method, path, body, headers)]))
    async def send_frames(frames):
        session.sent = frames
        asyncio.get_running_loop().call_soon(script, session._requests[7])
    session._send_frames = send_frames
    return session


def test_subscribe_streams_events_until_the_stream_ends():
    def script(request):
        request.on_frame(frame('response', event(1, 'delta.message_start', message_id='m')))
        request.on_frame(frame('chunk', event(2, 'delta.text_append', message_id='m', text='ok')))
        request.on_frame(frame('chunk', b'', ended=True))
    session = fake_session(script)
    seen, statuses = [], []
    status = asyncio.run(link.subscribe(session, lambda name, payload, seq: seen.append((name, payload.get('text'))), statuses.append))
    assert status == 200 and statuses == ['open']
    assert seen == [('delta.message_start', None), ('delta.text_append', 'ok')]
    method, path, body, headers = session.sent[0]
    assert (method, path, body) == ('POST', '/chat/subscribe', b'{}')
    assert ('Accept', 'application/x-ndjson') in [(h.key, h.value) for h in headers]
    assert session._requests == {}


def test_subscribe_reset_raises_and_cleans_up():
    session = fake_session(lambda request: request.on_frame(frame('reset')))
    with pytest.raises(ConnectionError):
        asyncio.run(link.subscribe(session, lambda *_: None))
    assert session._requests == {}


def test_identity_returns_result_only_on_success():
    body = json.dumps({'result': {'name': 'Muse', 'avatar': {'image_exists': True}}}).encode()
    session = fake_session(lambda request: request.on_frame(frame('response', body, ended=True)))
    assert asyncio.run(link.fetch_identity(session))['name'] == 'Muse'
    session = fake_session(lambda request: request.on_frame(frame('response', b'route', ended=True, status=403)))
    assert asyncio.run(link.fetch_identity(session)) is None


def png(size=(64, 32), kind='PNG'):
    buf = io.BytesIO()
    Image.new('RGB', size, (10, 10, 10)).save(buf, format=kind)
    return base64.b64encode(buf.getvalue()).decode()


def test_inline_image_command_validates_before_updating():
    assert 'display.draw_png' in COMMANDS
    state = DisplayState()
    executor = DisplayExecutor(state)
    assert executor.run('display.draw_png', {'data': png()})['ok']
    assert state.snapshot()['image_source'] == 'display.draw_png'
    first = state.image
    assert Image.open(io.BytesIO(first)).size == (480, 480)
    for bad in ('not base64!!', png(kind='GIF'), 'A' * 800_000, None, 'data:text/html;base64,' + png()):
        assert not executor.run('display.draw_png', {'data': bad})['ok']
    assert state.image == first
    assert state.snapshot()['commands_received'] == 1
    log = state.snapshot()['command_log']
    assert [entry['ok'] for entry in log] == [True, False, False, False, False, False]
    assert all('data' not in json.dumps(entry) for entry in log)


def test_command_log_records_caption_text_and_unsupported_commands():
    state = DisplayState()
    executor = DisplayExecutor(state)
    executor.run('display.set_caption', {'text': 'hello'})
    executor.run('system.run', {'command': 'id'})
    log = state.snapshot()['command_log']
    assert [(e['command'], e['ok'], e['detail']) for e in log] == [('display.set_caption', True, 'hello'), ('unsupported', False, None)]


class FakeLive:
    def __init__(self, connected=True):
        self.chat = ChatLog()
        self.sent = []
        self._connected = connected

    def connected(self):
        return self._connected

    def send(self, text):
        self.sent.append(text)
        return self.chat.add_user(text)


def post(base, body=b'{"text":"hi"}', **headers):
    defaults = {'Content-Type': 'application/json', 'Origin': base, 'X-Preview-Token': 'secret-token'}
    defaults.update(headers)
    request = urllib.request.Request(base + '/chat', data=body, headers={k: v for k, v in defaults.items() if v is not None})
    try:
        with urllib.request.urlopen(request) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def test_chat_post_requires_token_origin_and_registration():
    live = FakeLive()
    server = serve_preview(DisplayState(), chat=live, token='secret-token')
    base = f'http://127.0.0.1:{server.server_port}'
    try:
        assert post(base, **{'X-Preview-Token': None}) == 403
        assert post(base, **{'X-Preview-Token': 'wrong'}) == 403
        assert post(base, Origin=None) == 403
        assert post(base, Origin='http://evil.example') == 403
        assert post(base, Host='evil.example') == 403
        assert post(base, **{'Content-Type': 'text/plain'}) == 415
        assert post(base, body=b'{"text":""}') == 400
        assert post(base, body=json.dumps({'text': 'x' * 2001}).encode()) == 400
        assert post(base, body=b'x' * 9000) == 413
        assert live.sent == []
        assert post(base) == 202
        assert live.sent == ['hi']
        live._connected = False
        assert post(base) == 409
        with pytest.raises(urllib.error.HTTPError) as error:
            urllib.request.urlopen(base + '/chat')
        assert error.value.code == 403
        request = urllib.request.Request(base + '/chat', headers={'X-Preview-Token': 'secret-token'})
        assert json.load(urllib.request.urlopen(request))['messages'][0]['text'] == 'hi'
        page = urllib.request.urlopen(base + '/').read()
        state = urllib.request.urlopen(base + '/state').read()
        assert b'secret-token' not in page and b'secret-token' not in state
        assert b'"hi"' not in state
    finally:
        server.shutdown()
        server.server_close()


def test_chat_requires_a_token():
    with pytest.raises(ValueError):
        serve_preview(DisplayState(), chat=FakeLive(), token=None)


def test_live_link_sends_on_the_event_loop_and_records_ack():
    async def scenario():
        chat = ChatLog()
        live = LiveLink(asyncio.get_running_loop(), chat, DisplayState())
        session = SimpleNamespace(registered_at=1.0)
        async def send_chat(text):
            return {'ok': True, 'response': {'private': 'ignored'}}
        session.send_chat = send_chat
        live.session = session
        result = []
        thread = threading.Thread(target=lambda: result.append(live.send('hello')))
        thread.start()
        thread.join()
        for _ in range(50):
            await asyncio.sleep(0.01)
            if chat.snapshot()['messages'][0]['status'] != 'sending':
                break
        return chat.snapshot()
    snapshot = asyncio.run(scenario())
    assert snapshot['messages'][0]['status'] == 'sent'
    assert snapshot['stats']['acks'] == 1
    assert 'ignored' not in json.dumps(snapshot)


def test_reply_stream_reopens_while_the_session_is_current(monkeypatch):
    calls = []
    async def fake_subscribe(session, on_event, on_status):
        calls.append(session)
        on_status('open')
        if len(calls) >= 4:
            live.session = None  # session replaced; the loop must stop
        raise ConnectionError('stream lost')
    async def no_sleep(_seconds):
        return None
    monkeypatch.setattr(link, 'subscribe', fake_subscribe)
    monkeypatch.setattr('muse_mac.live.asyncio.sleep', no_sleep)
    session = SimpleNamespace(registered_at=1.0)
    live = LiveLink(None, ChatLog(), DisplayState())
    live.session = session
    asyncio.run(live._hold_subscription(session))
    assert len(calls) == 4
    assert live.chat.link_stats()['subscribe'] == 'lost'


def test_chat_log_counts_event_origins_without_content():
    chat = ChatLog(device_id='node-1')
    mine = {'device_id': 'node-1', 'originating_channel': 'sdk', 'chat_kind': 'direct'}
    other = {'device_id': 'phone-9', 'originating_channel': 'app', 'chat_kind': 'direct'}
    chat.apply('delta.message_start', {'message_id': 'm1', 'chat_context': mine})
    chat.apply('delta.text_append', {'message_id': 'm1', 'text': 'secret words'})
    chat.apply('delta.message_start', {'message_id': 'm2', 'chat_context': other})
    chat.apply('delta.message_done', {'message_id': 'm2', 'chat_context': other, 'text': 'x'})
    chat.apply('some.future_event', {'chat_context': {'device_id': 'phone-9', 'originating_channel': 'Not A Category!'}})
    stats = chat.link_stats()
    kinds = stats['event_kinds']
    chat.apply('delta.message_start', {'message_id': 'm3', 'chat_context': {'chat_kind': 'group'}})
    assert kinds['delta.message_start'] == {'this_mac': 1, 'other_device': 1, 'other_context': 0, 'no_context': 0}
    assert kinds['delta.text_append'] == {'this_mac': 1, 'other_device': 0, 'other_context': 0, 'no_context': 0}
    assert kinds['some.future_event']['other_device'] == 1
    assert stats['channels'] == {'sdk': 1, 'app': 2}
    stats = chat.link_stats()
    assert stats['event_kinds']['delta.message_start']['other_context'] == 1
    assert stats['messages_by_origin'] == {'this_mac': 1, 'other_device': 1, 'other_context': 1, 'no_context': 0}
    assert stats['event_shapes']['delta.text_append this_mac'] == {'message_id': 'str[2]', 'text': 'str[12]'}
    replies = chat.snapshot()['messages']
    assert [(m['mine'], m.get('channel')) for m in replies] == [(True, 'sdk'), (False, 'app'), (False, None)]
    chat.apply('approvals.snapshot', {'by_id': {'f3a9-0001': {'state': 'x'}}})
    assert chat.link_stats()['event_shapes']['approvals.snapshot no_context'] == {'by_id': {'<key>': {'state': 'str[1]'}}}
    assert 'secret' not in json.dumps(stats)
    assert 'phone-9' not in json.dumps(chat.snapshot())


def test_chat_log_keeps_reactions_by_message_id_on_the_guarded_route_only():
    chat = ChatLog(device_id='node-1')
    # Payload shape seen on /chat/subscribe on 2026-12-01 (reactions.updated).
    chat.apply('reactions.updated', {'message_id': 'd262eda8-3d57-4d7b-a177-c5daec1f4632', 'session_id': 's',
                                     'is_thread': False, 'reactions': [{'emoji': '👍'}]})
    chat.apply('reactions.updated', {'message_id': 'm2', 'reactions': [{'emoji': '🎉'}, {'emoji': 7}, 'x', {'emoji': 'y' * 100}]})
    chat.apply('reactions.updated', {'reactions': [{'emoji': '👀'}]})
    chat.apply('reactions.updated', {'message_id': 'm3', 'reactions': 'not a list'})
    reactions = chat.snapshot()['reactions']
    assert {k: v['emoji'] for k, v in reactions.items()} == {'d262eda8-3d57-4d7b-a177-c5daec1f4632': ['👍'], 'm2': ['🎉']}
    assert all(isinstance(v['at'], int) for v in reactions.values())
    assert chat.snapshot()['messages'] == [], 'a reaction is not a message'
    # An empty list is kept: it says the reactions were removed.
    chat.apply('reactions.updated', {'message_id': 'm2', 'reactions': []})
    assert chat.snapshot()['reactions']['m2']['emoji'] == []
    stats = json.dumps(chat.link_stats())
    assert 'd262eda8' not in stats and '👍' not in stats
    for i in range(300):
        chat.apply('reactions.updated', {'message_id': f'n{i}', 'reactions': [{'emoji': '👍'}]})
    reactions = chat.snapshot()['reactions']
    assert len(reactions) == 200 and 'n299' in reactions and 'd262eda8-3d57-4d7b-a177-c5daec1f4632' not in reactions


# A link card as the official Muse app caches it (seen 2026-12-02, contents
# replaced): kind external_link, data.url, displayText "[title](url)". The
# reply stream has not been seen carrying one yet, so these are guesses at
# where it can appear, all in that shape.
CARD = {'presentationId': 'widget-0', 'kind': 'external_link', 'presentationMessageId': 'card-1',
        'displayText': '[Someone (@someone) on X](https://x.com/someone/status/1)',
        'replyToText': '[Someone (@someone) on X](https://x.com/someone/status/1)',
        'state': {'version': 0, 'data': {}}, 'data': {'url': 'https://x.com/someone/status/1'},
        'hostMessageId': 'card-1'}
KEPT = {'kind': 'external_link', 'data': {'url': 'https://x.com/someone/status/1'},
        'displayText': '[Someone (@someone) on X](https://x.com/someone/status/1)'}


def test_chat_log_keeps_link_cards_on_the_reply_they_arrive_with():
    chat = ChatLog(device_id='node-1')
    context = {'device_id': 'node-1'}
    chat.apply('delta.message_start', {'message_id': 'm1', 'chat_context': context, 'presentations': [], 'resources': []})
    chat.apply('delta.text_append', {'message_id': 'm1', 'text': 'これだね：\n\n', 'presentations': [CARD], 'widgets': []})
    chat.apply('delta.message_done', {'message_id': 'm1', 'chat_context': context, 'presentations': [CARD, {'kind': 'browser_task'}]})
    [reply] = chat.snapshot()['messages']
    assert reply['text'] == 'これだね：\n\n'
    assert reply['presentations'] == [KEPT]


def test_chat_log_keeps_a_link_card_that_is_a_message_of_its_own():
    chat = ChatLog(device_id='node-1')
    context = {'device_id': 'node-1'}
    chat.apply('delta.message_done', {'message_id': 'host', 'chat_context': context, 'text': 'これだね：'})
    # As its own message under an event name the log does not fold yet.
    chat.apply('presentation.created', {'message_id': 'card-1', 'presentations': [CARD]})
    # Inside the finished turn's transcript, keyed the way the cache keys it.
    chat.apply('delta.message_done', {'message_id': 'host', 'chat_context': context, 'text': 'これだね：',
                                      'transcript': {'messages': [{'messageId': 'card-2', 'content': '',
                                                                   'presentationCarrier': True,
                                                                   'presentations': [dict(CARD, data={'url': 'https://example.com/a'},
                                                                                          displayText='')]}]}})
    messages = chat.snapshot()['messages']
    assert [(m['server_id'], m['text'], m['status'], [p['data']['url'] for p in m.get('presentations', [])]) for m in messages] == [
        ('host', 'これだね：', 'done', []),
        ('card-1', '', 'done', ['https://x.com/someone/status/1']),
        ('card-2', '', 'done', ['https://example.com/a']),
    ]


def test_chat_log_records_the_shape_of_cards_and_widgets_without_content():
    chat = ChatLog(device_id='node-1')
    chat.apply('delta.text_append', {'message_id': 'm1', 'text': 'x', 'presentations': [CARD],
                                     'widgets': [{'kind': 'option', 'data': {'options': ['secret choice']}}],
                                     'resources': []})
    chat.apply('delta.message_done', {'message_id': 'm1', 'transcript': {'messages': [{'id': 'card-9', 'presentations': [CARD]}]}})
    stats = chat.link_stats()
    shapes = stats['rich_shapes']
    assert shapes['delta.text_append presentations'] == [{'data': {'url': 'str[30]'}, 'displayText': 'str[57]', 'hostMessageId': 'str[6]',
                                                           'kind': 'str[13]', 'presentationId': 'str[8]',
                                                           'presentationMessageId': 'str[6]', 'replyToText': 'str[57]',
                                                           'state': {'data': 'dict', 'version': 'int'}}]
    assert shapes['delta.text_append widgets'] == [{'data': {'options': ['str[13]']}, 'kind': 'str[6]'}]
    assert 'delta.text_append resources' not in shapes, 'empty lists say nothing'
    message = shapes['delta.message_done transcript.messages#1']
    assert set(message) == {'id', 'presentations'} and message['presentations'][0]['kind'] == 'str[13]'
    assert shapes['delta.message_done transcript.messages.presentations'][0]['kind'] == 'str[13]'
    assert stats['presentation_kinds'] == {'external_link': 2, 'option': 1}
    # A card may come under a list name nobody has seen, or as a transcript
    # message with other fields: every non-empty list and every new set of
    # transcript fields is kept, up to a limit.
    chat.apply('delta.message_done', {'message_id': 'm2', 'actions': [{'kind': 'open_url', 'url': 'https://secret.example/'}],
                                      'transcript': {'messages': [{'id': 'a', 'content': 'secret text'},
                                                                  {'id': 'b', 'content': 'more secret'},
                                                                  {'messageId': 'c', 'content': '', 'presentationCarrier': True}]}})
    shapes = chat.link_stats()['rich_shapes']
    assert shapes['delta.message_done actions'] == [{'kind': 'str[8]', 'url': 'str[23]'}]
    assert shapes['delta.message_done transcript.messages#2'] == {'content': 'str[11]', 'id': 'str[1]'}
    assert shapes['delta.message_done transcript.messages#3'] == {'content': 'str[0]', 'messageId': 'str[1]', 'presentationCarrier': 'bool'}
    assert 'delta.message_done transcript.messages#4' not in shapes, 'the same fields again add nothing'
    for i in range(200):
        chat.apply(f'other.event_{i}', {'items': [{'kind': 'x'}]})
    assert len(chat.link_stats()['rich_shapes']) <= 64
    text = json.dumps(stats)
    assert 'x.com' not in text and 'secret' not in text and 'Someone' not in text
    assert 'secret' not in json.dumps(chat.link_stats())


TURN = json.loads((Path(__file__).parent / 'fixtures' / 'delta_presentation_turn.json').read_text())
TURN_URL = 'https://x.com/someone/status/1990000000000000001'


@pytest.mark.parametrize('order', [(0, 1), (1, 0)], ids=['card-first', 'owner-first'])
def test_chat_log_shows_a_delta_presentation_card_on_its_owner_message(order):
    chat = ChatLog(device_id=TURN['device_id'])
    for i in order:
        name, payload = TURN['events'][i]
        chat.apply(name, deepcopy(payload))
    messages = chat.snapshot()['messages']
    assert [(m['server_id'], m['text'], m['status'], m.get('mine'), m.get('presentations')) for m in messages] == [
        ('4f9cf112-0000-4000-8000-000000000abc', '', 'done', True,
         [{'kind': 'external_link', 'data': {'url': TURN_URL}, 'displayText': TURN_URL}]),
    ]
    assert chat.link_stats()['presentation_kinds'] == {'external_link': 1}
    assert TURN_URL not in json.dumps(chat.link_stats())


def test_chat_log_falls_back_to_fallback_text_when_a_card_has_no_url():
    chat = ChatLog(device_id=TURN['device_id'])
    payload = deepcopy(TURN['events'][0][1])
    payload['data'] = {'fallback_text': TURN_URL}
    chat.apply('delta.presentation', payload)
    [message] = chat.snapshot()['messages']
    assert message['presentations'][0]['data']['url'] == TURN_URL
    other = deepcopy(TURN['events'][0][1])
    other.update(message_id='other', data={'fallback_text': 'not a link'}, fallback_text='not a link')
    chat.apply('delta.presentation', other)
    assert [m['server_id'] for m in chat.snapshot()['messages']] == ['4f9cf112-0000-4000-8000-000000000abc']


def test_chat_log_hides_a_finished_reply_with_no_text_and_no_links():
    chat = ChatLog(device_id=TURN['device_id'])
    name, payload = TURN['events'][1]
    chat.apply(name, deepcopy(payload))
    assert chat.snapshot()['messages'] == []
    chat.apply('delta.message_start', {'message_id': 'm2', 'chat_context': {'device_id': TURN['device_id']}})
    assert [m['status'] for m in chat.snapshot()['messages']] == ['streaming'], 'a reply that has only started stays'


def test_pending_approvals_keep_title_app_and_expiry_for_the_token_guarded_chat_only():
    chat = ChatLog()
    sample = {  # the shape of the official app's own sample approval
        'approval_id': 'apr-1', 'status': 'pending', 'requested_at_ms': 1000, 'request_expires_at_ms': 601000,
        'decision_options': [{'kind': 'allow_once', 'label_text': 'Allow'}, {'kind': 'deny', 'label_text': 'Deny'}],
        'display': {'display_name': 'Robinhood', 'reason': 'approval required',
                    'permission_question': {'kind': 'connector_action', 'text': 'Allow {assistant} to place a trade?'}},
    }
    titled = {'approval_id': 'apr-2', 'display': {'card_title': 'Card title', 'summary_title': 'Summary'}}
    chat.apply('approvals.snapshot', {'pending_approvals': [
        sample, titled, {'approval_id': 'apr-3', 'status': 'decided'}, {'display': {}}, 'junk',
        {'approval_id': 'x' * 200}, {'approval_id': 'apr-4', 'display': {'reason': 'r' * 999}, 'request_expires_at_ms': True},
    ]})
    snapshot = chat.snapshot()
    assert snapshot['pending_approvals'] == 7
    assert snapshot['approvals'] == [
        {'id': 'apr-1', 'title': 'Allow {assistant} to place a trade?', 'app': 'Robinhood', 'expires_at': 601000, 'requested_at': 1000},
        {'id': 'apr-2', 'title': 'Card title', 'app': None, 'expires_at': None, 'requested_at': None},
        {'id': 'apr-4', 'title': 'r' * 300, 'app': None, 'expires_at': None, 'requested_at': None},
    ]
    assert 'Robinhood' not in json.dumps(chat.link_stats())
    chat.apply('approvals.snapshot', {'pending_approvals': []})
    assert chat.snapshot()['approvals'] == []
