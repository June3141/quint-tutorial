-- 在庫を商品ごとの行に移す。inventory の行は取り置き ID の採番と、全操作を直列化するロックのために残す
CREATE TABLE products (
    id TEXT PRIMARY KEY,
    stock BIGINT NOT NULL CHECK (stock >= 0)
);

-- 既存の在庫と取り置きは、1 種類だけだった商品 default のものとして引き継ぐ
INSERT INTO products (id, stock)
SELECT 'default', stock FROM inventory WHERE stock > 0 OR EXISTS (SELECT 1 FROM reservations);

ALTER TABLE reservations ADD COLUMN product TEXT REFERENCES products (id);
UPDATE reservations SET product = 'default';
ALTER TABLE reservations ALTER COLUMN product SET NOT NULL;

ALTER TABLE inventory DROP COLUMN stock;
