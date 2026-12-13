SELECT id, owner, product, quantity, status, expires_at
FROM reservations
WHERE product = $1
