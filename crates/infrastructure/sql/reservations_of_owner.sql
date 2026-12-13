-- $2 より後の ID を、ID の順に $3 件まで読む。$2 が NULL なら最初から
SELECT id, owner, product, quantity, status, expires_at
FROM reservations
WHERE owner = $1
  AND ($2::bigint IS NULL OR id > $2)
ORDER BY id
LIMIT $3
