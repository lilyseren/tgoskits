/* Bounded user-space lifecycle history. Never retain dereferenceable objects. */
struct scene_record {
    unsigned seq;
    const char *event;
    uintptr_t surface, view, ref, old_buffer, new_buffer;
    int mapped, view_mapped, width, height, ref_type;
    uint32_t output_mask; uintptr_t layer;
    char label[64], role[40];
};
static struct scene_record scene_records[128];
static unsigned scene_sequence;
static struct scene_record *scene_next(const char *event)
{
    unsigned seq=++scene_sequence;
    struct scene_record *r=&scene_records[(seq-1)%128];
    memset(r,0,sizeof(*r)); r->seq=seq; r->event=event;
    return r;
}
static void scene_surface(const char *event, struct weston_surface *s, struct weston_view *v)
{
    struct scene_record *r=scene_next(event);
    r->surface=(uintptr_t)s; r->view=(uintptr_t)v;
    r->ref=(uintptr_t)&s->buffer_ref;
    r->old_buffer=(uintptr_t)s->buffer_ref.buffer;
    r->new_buffer=r->old_buffer;
    if (!strcmp(event,"client-commit"))
        r->new_buffer=(uintptr_t)s->pending.buffer_ref.buffer;
    r->mapped=s->is_mapped; r->view_mapped=v ? v->is_mapped : -1;
    r->output_mask=v ? v->output_mask : 0;
    r->layer=v ? (uintptr_t)v->layer_link.layer : 0;
    r->width=s->width; r->height=s->height; r->ref_type=s->buffer_ref.type;
    snprintf(r->label,sizeof(r->label),"%s",s->label ? s->label : "-");
    snprintf(r->role,sizeof(r->role),"%s",s->role_name ? s->role_name : "-");
}
static void scene_buffer(struct weston_buffer_reference *ref, struct weston_buffer *buffer, int type)
{
    struct scene_record *r=scene_next("buffer-ref");
    r->ref=(uintptr_t)ref; r->old_buffer=(uintptr_t)ref->buffer;
    r->new_buffer=(uintptr_t)buffer; r->ref_type=type;
}
static void scene_dump(struct weston_output *output)
{
    struct weston_view *v;
    wl_list_for_each(v,&output->compositor->view_list,link)
        scene_surface("failure-current-view",v->surface,v);
    unsigned last=scene_sequence,first=last>128 ? last-127 : 1;
    weston_log("SCENE_FAILURE output=%s id=%u ready=%d records=%u..%u\n",
        output->name,output->id,output->ready,first,last);
    for(unsigned seq=first;seq<=last;seq++) {
        const struct scene_record *r=&scene_records[(seq-1)%128];
        weston_log("SCENE %u %s s=%#lx v=%#lx ref=%#lx buf=%#lx->%#lx map=%d/%d size=%dx%d type=%d mask=%#x layer=%#lx label=%s role=%s\n",
            r->seq,r->event,(unsigned long)r->surface,(unsigned long)r->view,
            (unsigned long)r->ref,(unsigned long)r->old_buffer,(unsigned long)r->new_buffer,
            r->mapped,r->view_mapped,r->width,r->height,r->ref_type,r->output_mask,(unsigned long)r->layer,r->label,r->role);
    }
}
