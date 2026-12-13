-- 自分の取り置きの一覧は、持ち主で絞って ID の順に区切って読む
CREATE INDEX reservations_by_owner ON reservations (owner, id);
