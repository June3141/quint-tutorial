-- 削除した利用者は認証できず、自分では取り消せないので、期限まで在庫を押さえ続けないよう取り消す。
-- 確定済みは在庫から引いてあるので取り消さない。期限切れは販売可能数に戻っていて、取り消しの規則でも取り消せない
UPDATE reservations
SET status = 'cancelled'
WHERE owner = $1
  AND status = 'reserved'
  AND expires_at > current_epoch()
