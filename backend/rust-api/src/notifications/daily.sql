with totals as (
    select count(*) as records,
        sum(case when legacy_details->>'lottery_participant_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_participant_count')::numeric end) as lj,
        sum(case when legacy_details->>'lottery_win_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_win_count')::numeric end) as lw,
        sum(case when legacy_details->>'red_bag_participant_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_participant_count')::numeric end) as rj,
        sum(case when legacy_details->>'red_bag_win_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_win_count')::numeric end) as rw,
        sum(case when legacy_details->>'lottery_win_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_win_diamond_count')::numeric end) as le,
        sum(case when legacy_details->>'red_bag_win_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_win_diamond_count')::numeric end) as re,
        sum(case when legacy_details->>'lottery_spend_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'lottery_spend_diamond_count')::numeric end) as ls,
        sum(case when legacy_details->>'red_bag_spend_diamond_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'red_bag_spend_diamond_count')::numeric end) as rs,
        sum(case when legacy_details->>'physical_count' ~ '^[0-9]+(\.[0-9]+)?$' then (legacy_details->>'physical_count')::numeric end) as ph
    from local_daily_history where user_id=$1 and kind='daily' and occurred_at>=$2 and occurred_at<$3
)
select coalesce(trim_scale(lj)::text,'0'),coalesce(trim_scale(lw)::text,'0'),
       coalesce(trim_scale(rj)::text,'0'),coalesce(trim_scale(rw)::text,'0'),
       coalesce(trim_scale(le)::text,'0'),coalesce(trim_scale(re)::text,'0'),
       coalesce(trim_scale(ls)::text,'0'),coalesce(trim_scale(rs)::text,'0'),
       coalesce(trim_scale(ph)::text,'0')
from totals where records>0
