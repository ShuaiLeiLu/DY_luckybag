insert into collected_bag_rooms as c(user_id,kind,activity_id,web_rid,end_time,
			room_id,online_total,lucky_count,lottery_type,hit_rate,lottery_metrics,red_bag)
		select $1,room.kind,room.activity_id,room.web_rid,room.end_time,room.room_id,room.online_total,room.lucky_count,
			room.lottery_type,room.hit_rate,room.lottery_metrics,room.red_bag
		from jsonb_to_recordset($2::jsonb) as room(kind text, activity_id text, web_rid text, end_time bigint,
			room_id text, online_total bigint, lucky_count bigint, lottery_type double precision, hit_rate double precision,
			lottery_metrics jsonb, red_bag jsonb)
		order by room.kind,room.activity_id
		on conflict (user_id,kind,activity_id) do update set
			room_id=coalesce(c.room_id,excluded.room_id),
			online_total=coalesce(c.online_total,excluded.online_total),
			lucky_count=coalesce(c.lucky_count,excluded.lucky_count),
			lottery_type=coalesce(c.lottery_type,excluded.lottery_type),
			hit_rate=coalesce(c.hit_rate,excluded.hit_rate),
			lottery_metrics=case
				when c.lottery_metrics is null then excluded.lottery_metrics
				when excluded.lottery_metrics is null then c.lottery_metrics
				else excluded.lottery_metrics || c.lottery_metrics
			end,
			red_bag=case
				when c.red_bag is null then excluded.red_bag
				when excluded.red_bag is null then c.red_bag
				else excluded.red_bag || c.red_bag
			end
		where c.web_rid=excluded.web_rid and c.end_time=excluded.end_time
		and (c.room_id is null or excluded.room_id is null or c.room_id=excluded.room_id)
		and (c.lottery_type is null or excluded.lottery_type is null or c.lottery_type=excluded.lottery_type)
		and (
			c.red_bag->>'type' is null or excluded.red_bag->>'type' is null or c.red_bag->>'type'=excluded.red_bag->>'type'
		) and (
			(c.room_id is null and excluded.room_id is not null) or
			(c.online_total is null and excluded.online_total is not null) or
			(c.lucky_count is null and excluded.lucky_count is not null) or
			(c.lottery_type is null and excluded.lottery_type is not null) or
			(c.hit_rate is null and excluded.hit_rate is not null) or
			(excluded.lottery_metrics is not null and not coalesce(c.lottery_metrics @> excluded.lottery_metrics, false)) or
			(excluded.red_bag is not null and not coalesce(c.red_bag @> excluded.red_bag, false)))
