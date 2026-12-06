update client_trajectory_captures set directory_packed=true, packed_directory=$3,
    packed_step_ids=array(select id from client_trajectory_steps
        where request_id=$1 and flow_run_id=$2 order by id),
    packed_content_ids=array(select distinct content_id from client_trajectory_sections
        where request_id=$1 and flow_run_id=$2 and content_id is not null order by content_id),
    legacy_section_locators=(select jsonb_object_agg(p.id::text,to_jsonb(p)) from client_trajectory_sections p
        join runtime_events e on e.id=p.event_id and e.flow_run_id=p.flow_run_id
        where p.request_id=$1 and p.flow_run_id=$2 and e.payload#>>'{_client_semantic_ref,section_id}'=p.id::text),
    emitted_response_ids=array(select distinct metadata->>'response_id' from client_trajectory_steps
        where request_id=$1 and flow_run_id=$2 and metadata->>'origin'='emitted'
          and metadata->>'response_id' is not null order by 1),
    (last_emitted_assistant_text,last_emitted_assistant_sequence)=(select content,event_sequence
        from unpacked_client_texts($2,$1) order by event_sequence desc limit 1)
where request_id=$1 and flow_run_id=$2
