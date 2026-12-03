with window_meta as (
		select w.id::text as win_id, w.name as win_name, g.name as grp_name,
			row_number() over (order by g.id, w.id) as win_seq,
			coalesce(w.wallet_diamonds,0)::numeric as wallet_diamonds
		from browser_windows w
		join browser_groups g on g.user_id=w.user_id and g.id=w.group_id
		where w.user_id=$1
	), filtered as (
		select id, occurred_at, group_name, item, quantity, legacy_details,
			coalesce(nullif(legacy_details->>'window_id',''), coalesce(legacy_details->>'window_name','') || '@' || group_name) as account_key,
			coalesce(legacy_details->>'window_id','') as window_id_text,
			coalesce(legacy_details->>'window_name','') as window_name,
			coalesce(nullif(legacy_details->>'date',''), to_char(occurred_at at time zone interval '+08:00','YYYY-MM-DD')) as stat_date,
			coalesce(case when legacy_details->>'lottery_participant_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_participant_count')::numeric end,0)::bigint as lottery_joins,
			coalesce(case when legacy_details->>'lottery_win_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_win_count')::numeric end,0)::bigint as lottery_wins,
			coalesce(case when legacy_details->>'lottery_win_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_win_diamond_count')::numeric end,0) as lottery_earned,
			coalesce(case when legacy_details->>'lottery_spend_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_spend_diamond_count')::numeric end,0) as lottery_spent,
			coalesce(case when legacy_details->>'red_bag_participant_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_participant_count')::numeric end,0)::bigint as red_joins,
			coalesce(case when legacy_details->>'red_bag_win_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_win_count')::numeric end,0)::bigint as red_wins,
			coalesce(case when legacy_details->>'red_bag_win_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_win_diamond_count')::numeric end,0) as red_earned,
			coalesce(case when legacy_details->>'red_bag_spend_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_spend_diamond_count')::numeric end,0) as red_spent,
			coalesce(case when legacy_details->>'physical_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'physical_count')::numeric end,0)::bigint as physical_count
		{filter}
	), enriched as (
		select f.*, coalesce(by_id.win_seq,by_name.win_seq,0) as win_seq,
			coalesce(by_id.wallet_diamonds,by_name.wallet_diamonds,0) as wallet_diamonds
		from filtered f
		left join window_meta by_id on by_id.win_id = f.window_id_text
		left join window_meta by_name on f.window_id_text = ''
			and by_name.win_name = f.window_name and by_name.grp_name = f.group_name
	)
