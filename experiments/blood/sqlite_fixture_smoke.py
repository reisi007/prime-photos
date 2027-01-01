import hashlib
from contextlib import closing
from pathlib import Path
import sqlite3, subprocess, sys, tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
base_rows = [('/synthetic/a.jpg', 'md5-a', 10, 11, '2027-01-01T00:00:00+00:00'), ('/synthetic/b.jpg', 'md5-b', 20, 22, '2027-01-01T00:00:00+00:00')]
queue = [(0, '/synthetic', '/synthetic/a.jpg'), (1, '/synthetic', '/synthetic/b.jpg')]
folder = [('/synthetic', 22, '2027-01-01T00:00:00+00:00')]

def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()

def setup(path, current):
    with closing(sqlite3.connect(path)) as db, db:
        db.executescript('''CREATE TABLE uploads(path TEXT PRIMARY KEY, md5 TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, uploaded_at TEXT NOT NULL);
        CREATE INDEX ix_uploads_md5 ON uploads(md5);
        CREATE TABLE folder_scan(path TEXT PRIMARY KEY,max_mtime INTEGER NOT NULL,scanned_at TEXT NOT NULL);
        CREATE TABLE one_time_queue(position INTEGER PRIMARY KEY, display_path TEXT NOT NULL, path TEXT NOT NULL);
        CREATE TABLE prime_fixture_marker(id INTEGER PRIMARY KEY);''')
        db.executemany('INSERT INTO uploads VALUES(?,?,?,?,?)', base_rows)
        db.executemany('INSERT INTO folder_scan VALUES(?,?,?)', folder)
        db.executemany('INSERT INTO one_time_queue VALUES(?,?,?)', reversed(queue))
        if current:
            db.execute("ALTER TABLE uploads ADD COLUMN origin TEXT NOT NULL DEFAULT 'uploaded'")
            db.execute('ALTER TABLE uploads ADD COLUMN node_id TEXT')
            db.execute("UPDATE uploads SET origin='content_skip', node_id='synthetic-node' WHERE path=?", (base_rows[1][0],))

def verify(path, current):
    with closing(sqlite3.connect(path.as_uri()+'?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert db.execute('PRAGMA index_info(ix_uploads_md5)').fetchall() == [(0,1,'md5')]
        expected = [base_rows[0]+('uploaded',None), base_rows[1]+(('content_skip','synthetic-node') if current else ('uploaded',None)), ('/synthetic/new.jpg','synthetic-digest',10,42,'2027-01-01T00:00:00+00:00','uploaded',None)]
        assert db.execute('SELECT path,md5,size,mtime,uploaded_at,origin,node_id FROM uploads ORDER BY path').fetchall() == expected
        assert db.execute('SELECT * FROM folder_scan ORDER BY path').fetchall() == folder
        assert db.execute('SELECT * FROM one_time_queue ORDER BY position').fetchall() == queue
        assert [x[1] for x in db.execute('PRAGMA table_info(uploads)')] == ['path','md5','size','mtime','uploaded_at','origin','node_id']

with tempfile.TemporaryDirectory(prefix='prime-blood-sqlite-') as tmp:
    root = Path(tmp)
    for current in (False, True):
        name = 'current' if current else 'legacy'
        original = root / f'{name}-original.sqlite3'
        copy = root / f'{name}-fixture.sqlite3'
        setup(original,current)
        baseline = sha(original)
        with closing(sqlite3.connect(original.as_uri()+'?mode=ro',uri=True)) as source, closing(sqlite3.connect(copy)) as dest:
            source.backup(dest)
        subprocess.run([str(binary), str(copy)], check=True, timeout=60)
        verify(copy,current)
        assert sha(original) == baseline
        print(f'{name}: exact rows, schema, index, rollback, integrity and source hash OK')
    malformed = root / 'malformed-fixture.sqlite3'
    with closing(sqlite3.connect(malformed)) as db, db:
        db.executescript('''CREATE TABLE uploads(path TEXT PRIMARY KEY, md5 TEXT NOT NULL, size INTEGER NOT NULL, uploaded_at TEXT NOT NULL);
        CREATE TABLE prime_fixture_marker(id INTEGER PRIMARY KEY);
        INSERT INTO uploads VALUES('/synthetic/a.jpg','md5-a',10,'2027-01-01T00:00:00+00:00');''')
    with closing(sqlite3.connect(malformed.as_uri()+'?mode=ro', uri=True)) as db:
        before = list(db.iterdump())
    r = subprocess.run([str(binary), str(malformed)], capture_output=True, timeout=60)
    assert r.returncode != 0, 'malformed schema must fail closed'
    with closing(sqlite3.connect(malformed.as_uri()+'?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert list(db.iterdump()) == before, 'failed migration changed schema or data'
    print('malformed legacy: rejected without schema or row loss')
    # Trigger an ordinary mid-migration DDL conflict after the additive column
    # operations on a separate synthetic legacy copy; all DDL must roll back.
    conflict_original = root / 'conflict-original.sqlite3'
    # The fixture executable intentionally accepts only a named temp root.
    conflict_dir = root / 'prime-blood-sqlite-conflict'
    conflict_dir.mkdir()
    conflict_copy = conflict_dir / 'malformed-fixture.sqlite3'
    setup(conflict_original, False)
    with closing(sqlite3.connect(conflict_original)) as db, db:
        db.execute('DROP INDEX ix_uploads_md5')
        db.execute('CREATE TABLE ix_uploads_md5(marker TEXT)')
        db.execute("INSERT INTO ix_uploads_md5 VALUES('synthetic marker')")
    baseline = sha(conflict_original)
    with closing(sqlite3.connect(conflict_original.as_uri()+'?mode=ro', uri=True)) as source, closing(sqlite3.connect(conflict_copy)) as dest:
        source.backup(dest)
    with closing(sqlite3.connect(conflict_copy.as_uri()+'?mode=ro', uri=True)) as db:
        before = list(db.iterdump())
    r = subprocess.run([str(binary), str(conflict_copy)], capture_output=True, timeout=60)
    assert r.returncode != 0, 'conflicting schema must fail closed'
    with closing(sqlite3.connect(conflict_copy.as_uri()+'?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert list(db.iterdump()) == before, 'failed DDL transaction modified schema or rows'
    assert sha(conflict_original) == baseline
    print('conflicting schema: additive DDL rolled back, original unchanged')
    wrong_dir = root / 'prime-blood-sqlite-wrongtype'
    wrong_dir.mkdir()
    wrong = wrong_dir / 'malformed-fixture.sqlite3'
    with closing(sqlite3.connect(wrong)) as db, db:
        db.executescript('''CREATE TABLE uploads(path TEXT PRIMARY KEY, md5 TEXT NOT NULL, size INTEGER NOT NULL, mtime TEXT NOT NULL, uploaded_at TEXT NOT NULL);
        CREATE TABLE prime_fixture_marker(id INTEGER PRIMARY KEY);
        INSERT INTO uploads VALUES('/synthetic/a.jpg','md5-a',10,'11','2027-01-01T00:00:00+00:00');''')
    with closing(sqlite3.connect(wrong.as_uri()+'?mode=ro', uri=True)) as db:
        before = list(db.iterdump())
    r = subprocess.run([str(binary), str(wrong)], capture_output=True, timeout=60)
    assert r.returncode != 0, 'incorrect legacy column type must fail closed'
    with closing(sqlite3.connect(wrong.as_uri()+'?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert list(db.iterdump()) == before, 'failed validation changed schema or rows'
    print('wrong column type: rejected without schema or row loss')
