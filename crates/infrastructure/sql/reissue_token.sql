-- 発行の仕方は register_user.sql と同じ。古いハッシュを上書きするので、古いトークンはこの時点で使えなくなる
WITH issued AS (
    SELECT replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '') AS token
)
UPDATE users
SET token_hash = sha256(convert_to(issued.token, 'UTF8'))
FROM issued
WHERE id = $1
  AND deleted_at IS NULL
RETURNING issued.token AS "token!"
