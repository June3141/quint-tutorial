-- 今の時刻 (UNIX 時刻の秒)。期限の判定とトークンの発行は、すべてこれで時刻を読む。
-- 接続に stock_reservation.now が設定されていれば、その値を使う。これは MBT が DB の時刻を
-- spec の時刻にそろえるための口で、本番では設定しないので clock_timestamp() を読む。
-- 実時間をずらして合わせると、テストが秒の境目をまたいだときに結果がぶれる
CREATE FUNCTION current_epoch() RETURNS bigint
LANGUAGE sql VOLATILE
AS $$
    SELECT COALESCE(
        nullif(current_setting('stock_reservation.now', true), '')::bigint,
        extract(epoch FROM clock_timestamp())::bigint
    )
$$;
