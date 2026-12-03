with requested as (
		select 'lottery' as kind, web_rid, position from unnest($2::text[]) with ordinality as x(web_rid,position)
		union all
		select 'redBag' as kind, web_rid, position from unnest($3::text[]) with ordinality as x(web_rid,position)
	)
	select r.kind,r.web_rid from requested r where not exists (
		select 1 from collected_bag_rooms c
		where c.user_id=$1 and c.kind=r.kind and c.web_rid=r.web_rid and c.end_time>$4
		and (not $5 or (c.room_id is not null and (
			(c.kind='lottery' and c.lottery_type is not null) or
			(c.kind='redBag' and c.red_bag->>'type' in ('1','2') and nullif(c.red_bag->>'redBagSubType','') is not null)
		)))
	) order by r.kind,r.position
