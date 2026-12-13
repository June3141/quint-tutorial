-- gen_random_uuid は暗号論的な乱数から作られる。2 つつなげて 244 ビットにする。
-- ON CONFLICT DO NOTHING で既存の利用者を上書きしない。上書きするとトークンが入れ替わり、なりすましになる
WITH issued AS (
    SELECT
        replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '') AS token,
        extract(epoch FROM clock_timestamp())::bigint + $3 AS expires_at
)
INSERT INTO users (id, token_hash, admin, token_expires_at)
SELECT $1, sha256(convert_to(token, 'UTF8')), $2, expires_at
FROM issued
ON CONFLICT (id) DO NOTHING
RETURNING
    (SELECT token FROM issued) AS "token!",
    token_expires_at AS expires_at
