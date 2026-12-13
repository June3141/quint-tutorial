-- 発行の仕方は register_user.sql と同じ。古いハッシュを上書きするので、古いトークンはこの時点で使えなくなる
WITH issued AS (
    SELECT
        replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '') AS token,
        extract(epoch FROM clock_timestamp())::bigint + $2 AS expires_at
)
UPDATE users
SET token_hash = sha256(convert_to(issued.token, 'UTF8')),
    token_expires_at = issued.expires_at
FROM issued
WHERE id = $1
  AND deleted_at IS NULL
RETURNING issued.token AS "token!", users.token_expires_at AS expires_at
