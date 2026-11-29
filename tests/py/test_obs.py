"""python3 -I tests/py/test_obs.py   (stdlib only; uses a temp DB, never data/obs.db)"""
import os, sys, json, tempfile, time, unittest, socket
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))); sys.path.insert(0, os.path.join(ROOT, "py"))
import obs


class T(unittest.TestCase):
    def tearDown(self):
        self.c.commit(); c = obs.pgdb.connect(autocommit=True); c.execute('drop schema if exists "%s" cascade' % self.p); c.close()

    def setUp(self):
        self.d = tempfile.mkdtemp(); self.p = "obs_test_%d_%d" % (os.getpid(), int(time.time() * 1e6) % 10**9); os.environ["ZOO_OBS_SCHEMA"] = self.p; self.c = obs.connect()

    def test_price(self):
        self.assertAlmostEqual(obs.price(1_000_000, 1_000_000), 0.75)

    def test_budget_windows(self):
        now = 1_000_000_000.0
        for ago_h, usd in ((1, 1.0), (4.9, 2.0), (5.1, 4.0), (24 * 6.9, 8.0), (24 * 7.1, 16.0)):
            self.c.execute("insert into llm_calls(ts,usd) values (?,?)", (now - ago_h * 3600, usd))
        b = obs.budget(now, self.c); self.assertAlmostEqual(b["h5"], 3.0); self.assertAlmostEqual(b["d7"], 15.0)
        obs.check_budget(8.9, now, self.c)                       # 3 + 8.9 < 12
        with self.assertRaises(obs.BudgetExceeded): obs.check_budget(9.1, now, self.c)
        os.environ["OBS_CAP_WEEK"] = "16"
        try:
            with self.assertRaises(obs.BudgetExceeded): obs.check_budget(1.5, now, self.c)   # week: 15 + 1.5 > 16
        finally: del os.environ["OBS_CAP_WEEK"]

    def test_run_context_and_llm(self):
        with obs.run("label", item="x", heartbeat=False, path=self.p) as r:
            r.metric("chunks", 5); self.assertGreater(obs.llm("m", 1000, 2000), 0)
        with self.assertRaises(ValueError):
            with obs.run("parse", item="y", heartbeat=False, path=self.p): raise ValueError("boom")
        rows = dict((i, (s, e)) for i, s, e in self.c.execute("select item,status,error from runs"))
        self.assertEqual(rows["x"][0], "ok"); self.assertEqual(rows["y"][0], "error"); self.assertIn("boom", rows["y"][1])
        self.assertEqual(self.c.execute("select count(*) from llm_calls where run_id is not null").fetchone()[0], 1)
        self.assertIsNone(obs.CURRENT)

    def test_dead_run_detection(self):
        now = time.time(); me = socket.gethostname()
        ins = lambda pid, hb: self.c.execute("insert into runs(step,host,pid,started,heartbeat,status) values ('label',?,?,?,?,'running')", (me, pid, hb, hb)).lastrowid
        dead = ins(2 ** 22 + 12345, now - 600)      # pid gone, stale heartbeat
        alive = ins(os.getpid(), now - 600)         # pid alive: kept
        fresh = ins(2 ** 22 + 999, now - 10)        # fresh heartbeat: kept
        self.assertEqual(obs.reap(self.c, now), [dead])
        st = dict(self.c.execute("select id,status from runs"))
        self.assertEqual((st[dead], st[alive], st[fresh]), ("killed", "running", "running"))

    def test_backfill_idempotent(self):
        root = os.path.join(self.d, "z"); ax = "2501.00001"; lib = os.path.join(root, "library", "arxiv", "2501", ax)
        os.makedirs(os.path.join(lib, "parsed")); os.makedirs(os.path.join(lib, "extract")); os.makedirs(os.path.join(root, "logs"))
        json.dump({"fetched": {"source.tar.gz": 1.8e9}, "parsed": {"chunks": 2, "bib": 1, "version": "latex-4", "input_sha": "ab"}}, open(os.path.join(lib, "status.json"), "w"))
        json.dump({"chunks": [{"kind": "table", "role": "other"}, {"kind": "para", "role": "method"}]}, open(os.path.join(lib, "parsed", "doc.json"), "w"))
        json.dump({"version": "v3", "model": "m", "stats": {"chunks": 2, "aligned": 2, "summary_quote_ok": 1, "claims_in": 4, "claims_kept": 2}, "usage": [{"prompt_tokens": 1000, "completion_tokens": 100}],
                   "new_ideas": 3, "judged": 7, "claims": 2, "missing": []}, open(os.path.join(lib, "extract", "paragraphs.v3.json"), "w"))
        old = time.time() - 3600; open(os.path.join(root, "logs", "v3-label-%s.log" % ax), "w").write("2 chunks, 3 requests, 10s, failed requests 0\nLABEL_ONLY: labels cached | tokens 500 50\n")
        os.utime(os.path.join(root, "logs", "v3-label-%s.log" % ax), (old, old))
        n1 = obs.backfill(root, self.c, log=lambda *_: None); snap = lambda: [self.c.execute("select count(*) from %s" % t).fetchone()[0] for t in ("runs", "metrics", "llm_calls")]
        s1 = snap(); n2 = obs.backfill(root, self.c, log=lambda *_: None)
        self.assertEqual(n1, n2); self.assertEqual(s1, snap()); self.assertEqual(n1["parse"], 1); self.assertEqual(n1["resolve"], 1); self.assertEqual(n1["label"], 1)
        m = dict(self.c.execute("select m.key,m.value from metrics m join runs r on r.id=m.run_id where r.key='resolve:%s'" % ax))
        self.assertEqual(m["quote_ok_pct"], 50.0); self.assertEqual(m["claims_kept_pct"], 50.0)
        tm = dict(self.c.execute("select m.key,m.value from metrics m join runs r on r.id=m.run_id where r.key='parse:%s'" % ax)); self.assertEqual(tm["tables"], 1.0)

    def test_eval_record(self):
        obs.eval_record("search-gold", "hybrid", "recall@10", 0.7, git="abc", path=self.p)
        self.assertEqual(self.c.execute("select suite,value,git from evals").fetchall(), [("search-gold", 0.7, "abc")])


if __name__ == "__main__": unittest.main()
