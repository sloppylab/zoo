-- Reading guide per paper for the one-paper-at-a-time path (#/learn): Haiku-written questions and, for papers without labels, key ideas.
-- Filled by scripts/load_learn.py from seeds/learn_cards.jsonl (written by scripts/learn_cards.py), never hand-edited.
CREATE TABLE IF NOT EXISTS learn_cards (
  arxiv_id text PRIMARY KEY,
  prompt text NOT NULL,         -- prompt version, a bump regenerates the card
  model text NOT NULL,
  made_at text,
  questions text NOT NULL,      -- JSON [{q, where}]
  ideas text NOT NULL           -- JSON [{name, what, quote, slug}] (only for papers without paragraph labels)
);
