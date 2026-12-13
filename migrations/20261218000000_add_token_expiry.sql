-- 既存のトークンは、このマイグレーションの時点から TOKEN_TTL (90 日) で切れる。
-- 期限なしのまま残すと、漏れたトークンがいつまでも使える
ALTER TABLE users ADD COLUMN token_expires_at BIGINT;
UPDATE users SET token_expires_at = extract(epoch FROM now())::bigint + 7776000;
ALTER TABLE users ALTER COLUMN token_expires_at SET NOT NULL;
