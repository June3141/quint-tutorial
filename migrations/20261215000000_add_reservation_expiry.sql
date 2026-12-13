-- 期限は UNIX 時刻の秒で持つ。ドメインの u64 の秒とそのまま対応させる
ALTER TABLE reservations ADD COLUMN expires_at BIGINT;
-- 既存の取り置きには、このマイグレーションの時刻から有効期間 (900 秒) を与える。いきなり期限切れにはしない
UPDATE reservations SET expires_at = extract(epoch FROM now())::bigint + 900;
ALTER TABLE reservations ALTER COLUMN expires_at SET NOT NULL;
