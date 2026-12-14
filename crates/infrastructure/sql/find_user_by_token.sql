SELECT id, admin
FROM users
WHERE token_hash = sha256(convert_to($1, 'UTF8'))
  AND deleted_at IS NULL
  AND token_expires_at > extract(epoch FROM clock_timestamp())::bigint
