# SPDX-License-Identifier: Apache-2.0
# Added for NotchMuse: token from stdin and the identity mode.
import io
import subprocess
import sys
import pytest
from muse_mac.secrets import read_token_stdin

SYNTHETIC = 'mgst_' + 'A' * 43


def test_token_from_stdin_line():
    assert read_token_stdin(io.StringIO(SYNTHETIC + '\n')) == SYNTHETIC
    with pytest.raises(ValueError):
        read_token_stdin(io.StringIO('not-a-token\n'))
    with pytest.raises(ValueError):
        read_token_stdin(io.StringIO('\n'))
    assert read_token_stdin(io.StringIO('\n'), required=False) is None
    assert read_token_stdin(io.StringIO(''), required=False) is None


def run_cli(*args, stdin=''):
    return subprocess.run([sys.executable, '-c', 'import sys; from muse_mac.host import main; sys.exit(main())', *args],
                          input=stdin, capture_output=True, text=True, timeout=30)


def test_identity_prints_only_name_and_pairing_flag(tmp_path):
    state = tmp_path / 'state'
    first = run_cli('identity', '--state-dir', str(state))
    assert first.returncode == 0
    lines = first.stdout.splitlines()
    assert lines[0].startswith('Gadget: MuseGadget') and len(lines[0]) == len('Gadget: MuseGadget') + 6
    assert lines[1] == 'Paired: no'
    again = run_cli('identity', '--state-dir', str(state))
    assert again.stdout == first.stdout
    (state / 'pairing.json').write_text('{}')
    assert run_cli('identity', '--state-dir', str(state)).stdout.splitlines()[1] == 'Paired: yes'


def test_run_without_pairing_reads_stdin_and_stops_before_bluetooth(tmp_path):
    result = run_cli('run', '--no-browser', '--token-stdin', '--state-dir', str(tmp_path / 's'), stdin='\n')
    assert result.returncode == 1
    assert 'Not paired yet' in result.stdout
    bad = run_cli('pair', '--no-browser', '--token-stdin', '--state-dir', str(tmp_path / 's'), stdin='\n')
    assert bad.returncode == 1 and 'invalid Muse SDK token' in bad.stdout


def test_long_activity_codes_are_kept():
    from muse_mac.live import _category
    assert _category('waiting_for_subagents') == 'waiting_for_subagents'
    assert _category('Not A Code') is None
    assert _category('x' * 33) is None
