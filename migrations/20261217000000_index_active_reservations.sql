-- 在庫を読むときは、商品の取り置きのうち取り置き中のものだけを期限で絞って読む。
-- 確定・取り消し済みの取り置きは増え続けるので、索引に含めない
CREATE INDEX reservations_reserved_by_product
    ON reservations (product, expires_at)
    WHERE status = 'reserved';
