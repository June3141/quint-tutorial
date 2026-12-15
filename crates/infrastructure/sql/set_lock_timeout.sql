-- このトランザクションの中だけ、ロックを待つ上限を決める (第 3 引数 true でトランザクション限り)
SELECT set_config('lock_timeout', $1, true) AS "lock_timeout!"
