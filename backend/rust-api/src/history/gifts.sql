with selected as (
		select id, occurred_at, quantity,
			to_char(coalesce(case when legacy_details->>'send_date' ~ '^[0-9]{12,14}$'
				then to_timestamp((legacy_details->>'send_date')::double precision / 1000) end,
				occurred_at) at time zone interval '+08:00','YYYY-MM-DD') as day,
			coalesce(nullif(legacy_details->>'room_id', ''), nullif(legacy_details->>'web_rid', ''),
				legacy_details->>'room_title', '') as room_key,
			nullif(legacy_details->>'room_title', '') as room_title,
			coalesce(legacy_details->>'gift_name', item) as gift_name,
			case when legacy_details->>'unit_diamond' ~ '^[0-9]{1,19}$'
				then (legacy_details->>'unit_diamond')::numeric end as integer_diamonds,
			case when jsonb_typeof(legacy_details->'unit_diamond') = 'number'
				or legacy_details->>'unit_diamond' ~ '^[0-9]{1,19}$'
				then (legacy_details->>'unit_diamond')::numeric end as diamonds
		{filter}
	), grouped as (
		select case grouping(day,room_key,gift_name)
				when 3 then 'day' when 5 then 'room' when 6 then 'gift' else 'summary' end as dimension,
			case grouping(day,room_key,gift_name)
				when 3 then day when 5 then room_key when 6 then gift_name else '' end as key,
			count(*) as records, sum(quantity) as quantity,
			count(integer_diamonds) as recorded, coalesce(sum(integer_diamonds),0) as integer_diamonds,
			count(*) filter (where diamonds > 0) as known_value_count,
			count(*) filter (where diamonds <= 0) as unknown_value_count,
			coalesce(sum(diamonds),0) as diamonds, max(occurred_at) as last_sent_at
		from selected group by grouping sets ((),(day),(room_key),(gift_name))
		having count(*)>0
	), ranked as (
		select *, row_number() over (partition by dimension order by
			case when dimension='day' then key end desc,
			case when dimension='room' then diamonds end desc, records desc,
			case when dimension='gift' then diamonds end desc,
			case when dimension='room' then last_sent_at end desc, key) as rank
		from grouped
	), visible as (
		select * from ranked where rank<=20
	), room_labels as (
		select distinct on (s.room_key) s.room_key,s.room_title
		from selected s join visible v on v.dimension='room' and v.key=s.room_key
		where s.room_title is not null order by s.room_key,s.occurred_at desc,s.id desc
	)
	select dimension,case when dimension='summary' then ''
		else coalesce(room_title,nullif(key,''),'未记录') end as label,
		records,recorded,integer_diamonds::text,known_value_count,unknown_value_count,trim_scale(diamonds)::text,
		case when dimension='summary' then quantity::bigint else 0 end
	from visible left join room_labels on dimension='room' and key=room_key order by dimension,rank
