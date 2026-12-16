-- 今の時刻 (UNIX 時刻の秒)。接続に stock_reservation.now が設定されていれば、その値を使う。
-- これは MBT が DB の時刻を spec の時刻にそろえるための口で、本番では設定しないので clock_timestamp() を読む。
-- 実時間の時刻を期限だけずらして合わせると、テストが秒の境目をまたいだときに結果がぶれる
SELECT COALESCE(
    nullif(current_setting('stock_reservation.now', true), '')::bigint,
    extract(epoch FROM clock_timestamp())::bigint
) AS "now!"
