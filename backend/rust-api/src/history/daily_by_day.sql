
		select 'daily'::text as kind, occurred_at, group_name, item, quantity,
			coalesce(legacy_details,'{}'::jsonb) || jsonb_strip_nulls(jsonb_build_object(
				'date',stat_date,'window_seq',nullif(win_seq,0),'wallet_diamonds',trim_scale(wallet_diamonds)
			)) as legacy_details
from enriched
