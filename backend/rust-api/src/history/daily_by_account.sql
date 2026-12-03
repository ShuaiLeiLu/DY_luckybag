with aggregated as (
			select max(occurred_at) as occurred_at, group_name, max(window_name) as window_name,
				max(window_id_text) as window_id_text, max(win_seq) as win_seq, max(wallet_diamonds) as wallet_diamonds,
				min(stat_date) as first_active_date, max(stat_date) as last_active_date,
				sum(quantity)::bigint as quantity,
				sum(lottery_joins)::bigint as lottery_joins, sum(lottery_wins)::bigint as lottery_wins,
				sum(lottery_earned) as lottery_earned, sum(lottery_spent) as lottery_spent,
				sum(red_joins)::bigint as red_joins, sum(red_wins)::bigint as red_wins,
				sum(red_earned) as red_earned, sum(red_spent) as red_spent,
				sum(physical_count)::bigint as physical_count
			from enriched group by account_key, group_name
		)
		select 'daily'::text as kind, occurred_at, group_name,
			'直播活动账号汇总'::text as item, quantity,
			jsonb_build_object(
				'source','liveActivity','granularity','account',
				'window_id',nullif(window_id_text,''),'window_seq',nullif(win_seq,0),
				'window_name',window_name,'group_name',group_name,
				'first_active_date',first_active_date,'last_active_date',last_active_date,
				'lottery_participant_count',lottery_joins,'lottery_win_count',lottery_wins,
				'lottery_win_diamond_count',trim_scale(lottery_earned),'lottery_spend_diamond_count',trim_scale(lottery_spent),
				'red_bag_participant_count',red_joins,'red_bag_win_count',red_wins,
				'red_bag_win_diamond_count',trim_scale(red_earned),'red_bag_spend_diamond_count',trim_scale(red_spent),
				'wallet_diamonds',trim_scale(wallet_diamonds),'physical_count',physical_count
			) as legacy_details
from aggregated
