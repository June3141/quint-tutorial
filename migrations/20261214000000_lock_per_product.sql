-- 商品ごとの行をロックするので、取り置き ID を全体のロックで直列化した「読んで +1 して書き戻す」では採番できない。
-- 別の商品の取り置きが同じ ID を読むため。シーケンスは書く瞬間に採番するので、ロックの外でも重ならない
CREATE SEQUENCE reservation_ids MINVALUE 0;
SELECT setval('reservation_ids', next_id, false) FROM inventory;

DROP TABLE inventory;
