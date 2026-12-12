-- トークンは平文で持たない。DB の中身が漏れても、そのままでは API を呼べないようにする
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE,
    admin BOOLEAN NOT NULL DEFAULT false
);

-- 既存の取り置きには持ち主がいないので、取り置きが残っている DB ではこの追加は失敗する
ALTER TABLE reservations ADD COLUMN owner TEXT NOT NULL REFERENCES users (id);
