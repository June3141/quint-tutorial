-- 商品は 1 種類だけなので在庫は 1 行。id を TRUE に固定して 2 行目を作れなくする
CREATE TABLE inventory (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    stock BIGINT NOT NULL CHECK (stock >= 0),
    next_id BIGINT NOT NULL CHECK (next_id >= 0)
);

INSERT INTO inventory (stock, next_id) VALUES (0, 0);

CREATE TABLE reservations (
    id BIGINT PRIMARY KEY CHECK (id >= 0),
    quantity BIGINT NOT NULL CHECK (quantity > 0),
    status TEXT NOT NULL CHECK (status IN ('reserved', 'confirmed', 'cancelled'))
);
