-- 販売可能数に効く期限内の取り置きと、操作する取り置き ($3) だけを読む。
-- status = 'reserved' AND expires_at > $2 は Reservation::is_active と同じ条件で、
-- これより狭めると期限内の取り置きを読み落とし、売り越す
SELECT id, owner, product, quantity, status, expires_at
FROM reservations
WHERE product = $1
  AND ((status = 'reserved' AND expires_at > $2) OR id = $3)
