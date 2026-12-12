/*
This file is part of the SunVox library.
Copyright (C) 2007 - 2025 Alexander Zolotov <nightradio@gmail.com>
WarmPlace.ru

MINIFIED VERSION

License: (MIT)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
*/

#include "sundog.h"
#include "sunvox_engine.h"
#include "psynth/psynths_sampler.h"
static bool check_signature( sfs_file f )
{
    uint8_t sign[ 8 ];
    memset( sign, 0, sizeof( sign ) );
    sfs_rewind( f );
    sfs_read( sign, 8, 1, f );
    if( memcmp( sign, g_sunvox_sign, sizeof( sign ) ) == 0 ) return true;
    sfs_rewind( f );
    return false;
}
int sunvox_load_proj_from_fd( sfs_file f, uint load_flags, sunvox_engine* s )
{
    int rv = 0;
    if( !check_signature( f ) ) return -1;
    sunvox_load_state* st = sunvox_new_load_state( s, f );
    bool load_patterns = false;
    bool load_modules = false;
    if( !( load_flags & SUNVOX_PROJ_LOAD_MERGE ) )
    {
        load_patterns = true;
        load_modules = true;
    }
    if( load_flags & SUNVOX_PROJ_LOAD_MERGE_PATTERNS ) load_patterns = true;
    if( load_flags & SUNVOX_PROJ_LOAD_MERGE_MODULES ) load_modules = true;
    if( load_flags & SUNVOX_PROJ_LOAD_MERGE )
    {
        bool stop = true;
        if( load_modules && !load_patterns ) stop = false;
        if( stop && s->playing ) sunvox_stop( s );
        SUNVOX_SOUND_STREAM_CONTROL( s, SUNVOX_STREAM_STOP );
    }
    else
    {
        sunvox_engine_close( s );
        uint engine_flags = ( s->flags & ~SUNVOX_FLAG_DEFAULT_CONTENT ) | SUNVOX_FLAG_DONT_START;
        if( load_flags & SUNVOX_PROJ_LOAD_CREATE_PATTERN )
            engine_flags |= SUNVOX_FLAG_CREATE_PATTERN;
        sunvox_engine_init( engine_flags, s->freq, s->win, s->ss, s->stream_control, s->stream_control_data, s );
        if( load_flags & SUNVOX_PROJ_LOAD_BACKUP_REQUIRED )
        {
            s->prev_change_counter1 = -1;
            s->prev_change_counter2 = -1;
        }
        if( load_flags & SUNVOX_PROJ_LOAD_SET_BASE_VERSION_TO_CURRENT )
            s->base_version = SUNVOX_ENGINE_VERSION;
        else
            s->base_version = 0x01070000;
        s->net->base_host_version = s->base_version;
        for( uint sn = 1; sn < s->net->mods_num; sn++ )
        {
            if( s->net->mods[ sn ].flags & PSYNTH_FLAG_EXISTS )
                psynth_remove_module( sn, s->net );
        }
        s->flags &= ~( SUNVOX_FLAG_SUPERTRACKS | SUNVOX_FLAG_NO_TONE_PORTA_ON_TICK0 | SUNVOX_FLAG_NO_VOL_SLIDE_ON_TICK0 | SUNVOX_FLAG_KBD_ROUNDROBIN );
        s->jump_request_mode = 0;
        for( int i = 0; i < SUPERTRACK_BITARRAY_SIZE; i++ )
            s->supertrack_mute[ i ] = 0;
    }
    bool loading = true;
    void* pat_data = NULL;
    char* pat_name = NULL;
    int pat_channels = 0;
    int pat_lines = 0;
    int pat_ysize = 0;
    void* pat_icon = NULL;
    uint pat_parent_id = 0;
    bool pat_parent_id_loaded = false;
    int pat_parent = -1;
    uint pat_flags = 0;
    uint pat_parent_flags = 0;
    int pat_x = 0;
    int pat_y = 0;
    int pat_cnt = 0;
    ssymtab* pat_remap = NULL;
    uint8_t pat_fg[ 3 ];
    uint8_t pat_bg[ 3 ];
    pat_fg[ 0 ] = 0;
    pat_fg[ 1 ] = 0;
    pat_fg[ 2 ] = 0;
    pat_bg[ 0 ] = 255;
    pat_bg[ 1 ] = 255;
    pat_bg[ 2 ] = 255;
    uint s_flags = 0;
    char s_name[ 32 + 1 ]; s_name[ 0 ] = 0;
    PS_RETTYPE (*s_module)( PSYNTH_MODULE_HANDLER_PARAMETERS ) = NULL;
    int s_x = 0;
    int s_y = 0;
    int s_z = 0;
    int s_scale = 256;
    uint s_visualizer_pars = 0;
    bool s_visual_pars_exist = 0;
    uint8_t s_color[ 3 ];
    memset( &s_color, 255, 3 );
    int s_finetune = 0;
    int s_relative_note = 0;
    int* s_links = NULL;
    int* s_links2 = NULL;
    int** s_links2_list = NULL;
    int* s_links0 = NULL;
    PS_CTYPE* s_ctls = NULL;
    uint* s_midi_pars = NULL;
    char* s_midi_out_name = NULL;
    int s_midi_out_ch = 0;
    int s_midi_out_bank = -1;
    int s_midi_out_prog = -1;
    uint s_midi_in_flags = 0;
    int s_cnt = 0;
    ssymtab* s_remap = NULL;
    uint c_num = 0;
    int chunk_num = 0;
    int chunks_num = 0;
    psynth_chunk* chunks = NULL;
    uint32_t prev_version = 0;
    uint32_t new_mod_flags2 = 0;
    if( load_flags & SUNVOX_PROJ_LOAD_KEEP_JUSTLOADED ) new_mod_flags2 = PSYNTH_FLAG2_JUST_LOADED;
    const int mod_xstep = 128;
    const int mod_ystep = 144;
    while( loading )
    {
        if( load_block( st ) ) { rv = 2; break; }
        if( st->block_id == -1 ) break;
        if( !( load_flags & SUNVOX_PROJ_LOAD_MERGE ) )
        {
            switch( st->block_id )
            {
                case BID_BVER:
                    if( ( load_flags & SUNVOX_PROJ_LOAD_SET_BASE_VERSION_TO_CURRENT ) == 0 )
                    {
                        s->base_version = st->block_data_int;
                        s->net->base_host_version = s->base_version;
                    }
                    continue;
                    break;
                case BID_VERS: prev_version = st->block_data_int; continue; break;
                case BID_FLGS:
                    if( st->block_data_int & ( 1 << 0 ) ) s->flags |= SUNVOX_FLAG_SUPERTRACKS;
                    if( st->block_data_int & ( 1 << 1 ) ) s->flags |= SUNVOX_FLAG_NO_TONE_PORTA_ON_TICK0;
                    if( st->block_data_int & ( 1 << 2 ) ) s->flags |= SUNVOX_FLAG_NO_VOL_SLIDE_ON_TICK0;
                    if( st->block_data_int & ( 1 << 3 ) ) s->flags |= SUNVOX_FLAG_KBD_ROUNDROBIN;
                    if( st->block_data_int & ( 1 << 4 ) ) s->net->midi_out_7bit = 1; else s->net->midi_out_7bit = 0;
                    continue;
                    break;
                case BID_SFGS: s->sync_flags = st->block_data_int; continue; break;
                case BID_BPM: s->bpm = st->block_data_int; if( s->bpm == 0 ) s->bpm = 125; continue; break;
                case BID_SPED: s->speed = st->block_data_int; if( s->speed == 0 ) s->speed = 6; continue; break;
                case BID_TGRD: s->tgrid = st->block_data_int; continue; break;
                case BID_TGD2: s->tgrid2 = st->block_data_int; continue; break;
                case BID_NAME:
                    if( ( load_flags & SUNVOX_PROJ_LOAD_IGNORE_EMPTY_NAME ) && st->block_data && ((char*)st->block_data)[ 0 ] == 0 )
                    {
                    }
                    else
                    {
                        if( ( load_flags & SUNVOX_PROJ_LOAD_WITHOUT_NAME ) == 0 )
                        {
                            if( s->proj_name ) smem_free( s->proj_name );
                            s->proj_name = (char*)st->block_data;
                            st->block_data = NULL;
                        }
                    }
                    continue;
                    break;
                case BID_GVOL: s->net->global_volume = st->block_data_int; continue; break;
                case BID_MSCL: s->module_scale = st->block_data_int; continue; break;
                case BID_MZOO: s->module_zoom = st->block_data_int; continue; break;
                case BID_MXOF: s->xoffset = st->block_data_int; continue; break;
                case BID_MYOF: s->yoffset = st->block_data_int; continue; break;
                case BID_LMSK: s->layers_mask = st->block_data_int; continue; break;
                case BID_CURL: s->cur_layer = st->block_data_int; continue; break;
                case BID_TIME:
                    s->line_counter = st->block_data_int;
#ifdef SUNVOX_GUI
                    s->center_timeline_request = 1;
#endif
                    continue;
                    break;
                case BID_REPS: s->restart_pos = st->block_data_int; continue; break;
                case BID_SELS: s->selected_module = st->block_data_int; continue; break;
                case BID_LGEN: s->last_selected_generator = st->block_data_int; continue; break;
                case BID_PATN: s->pat_num = st->block_data_int; continue; break;
                case BID_PATT: s->pat_track = st->block_data_int; continue; break;
                case BID_PATL: s->pat_line = st->block_data_int; continue; break;
                case BID_STMT:
                {
                    uint32_t* mute = (uint32_t*)st->block_data;
                    for( int i = 0; i < SUPERTRACK_BITARRAY_SIZE && i < (int)( st->block_size / sizeof( uint32_t ) ); i++ )
                        s->supertrack_mute[ i ] = mute[ i ];
                    continue;
                    break;
                }
                case BID_JAMD: s->jump_request_mode = st->block_data_int; continue; break;
            }
        }
        if( load_patterns )
        {
            switch( st->block_id )
            {
                case BID_PDTA: pat_data = st->block_data; st->block_data = NULL; continue; break;
                case BID_PNME:
                {
                    pat_name = (char*)st->block_data; st->block_data = NULL;
                    size_t old_size = smem_get_size( pat_name );
                    pat_name = SMEM_ZRESIZE2( pat_name, char, old_size + 4 );
                    continue;
                    break;
                }
                case BID_PLIN: pat_lines = st->block_data_int; continue; break;
                case BID_PCHN: pat_channels = st->block_data_int; continue; break;
                case BID_PYSZ: pat_ysize = st->block_data_int; continue; break;
                case BID_PICO: pat_icon = st->block_data; st->block_data = NULL; continue; break;
                case BID_PPAR: pat_parent = st->block_data_int; continue; break;
                case BID_PPAR2: pat_parent_id = st->block_data_int; pat_parent_id_loaded = true; continue; break;
                case BID_PFLG: pat_parent_flags = st->block_data_int; continue; break;
                case BID_PFFF: pat_flags = st->block_data_int; continue; break;
                case BID_PXXX: pat_x = st->block_data_int; continue; break;
                case BID_PYYY: pat_y = st->block_data_int; continue; break;
                case BID_PFGC: smem_copy( pat_fg, st->block_data, 3 ); continue; break;
                case BID_PBGC: smem_copy( pat_bg, st->block_data, 3 ); continue; break;
                case BID_PEND:
                {
                    int pat_num;
                    if( pat_parent >= 0 )
                    {
                        pat_num = sunvox_new_pattern_empty_clone( pat_parent, pat_x, pat_y, s );
                    }
                    else
                    {
                        pat_num = sunvox_new_pattern( pat_lines, pat_channels, pat_x, pat_y, 0, s );
                    }
                    if( pat_num < 0 ) { rv = 3; loading = false; break; }
                    sunvox_pattern_info* pat_info = &s->pats_info[ pat_num ];
                    pat_info->flags = pat_flags | SUNVOX_PATTERN_INFO_FLAG_JUST_LOADED;
                    if( pat_parent >= 0 )
                    {
                        pat_info->flags |= SUNVOX_PATTERN_INFO_FLAG_CLONE;
                        if( pat_parent_id_loaded )
                        {
                            pat_info->parent_num = -1;
                            for( int i = 0; i < s->pats_num; i++ )
                            {
                                sunvox_pattern* p = sunvox_get_pattern( i, s );
                                sunvox_pattern_info* pinfo = sunvox_get_pattern_info( i, s );
                                if( p && !( pinfo->flags & SUNVOX_PATTERN_INFO_FLAG_CLONE ) )
                                {
                                    if( p->id == pat_parent_id )
                                    {
                                        pat_info->parent_num = i;
                                        break;
                                    }
                                }
                            }
                            if( pat_info->parent_num == -1 )
                            {
                                slog( "Can't find the parent pat. with ID %x. Clone will be removed.\n", pat_parent_id );
                                sunvox_remove_pattern( pat_num, s );
                            }
                        }
                    }
                    else
                    {
                        pat_info->flags &= ~SUNVOX_PATTERN_INFO_FLAG_CLONE;
                        if( pat_icon == 0 || pat_lines <= 0 || pat_channels <= 0 )
                        {
                            sunvox_remove_pattern( pat_num, s );
                        }
                        else
                        {
                            sunvox_pattern* pat = s->pats[ pat_num ];
                            smem_free( pat->data );
                            smem_free( pat->name );
#ifdef SUNVOX_LIB
                            if( prev_version < 0x01090500 )
                            {
                                sunvox_note* nn = (sunvox_note*)pat_data;
                                for( int i = 0; i < pat_channels * pat_lines; i++ )
                                {
                                    if( nn->mod > 255 )
                                    {
                                        nn->mod &= 255;
                                    }
                                    nn++;
                                }
                            }
#endif
                            pat->data = (sunvox_note*)pat_data;
                            pat->name = pat_name;
                            pat->flags = pat_parent_flags;
                            pat_data = NULL;
                            pat_name = NULL;
                            pat_parent_flags = 0;
                            pat->data_xsize = pat_channels;
                            pat->data_ysize = pat_lines;
                            smem_copy( pat->icon, pat_icon, 32 );
                            smem_copy( pat->fg, pat_fg, 3 );
                            smem_copy( pat->bg, pat_bg, 3 );
                            smem_free( pat_icon );
                            pat_icon = NULL;
                            pat->ysize = pat_ysize;
                            sunvox_make_icon( pat_num, s );
                            if( pat_cnt != pat_num && pat_remap == 0 )
                            {
                                pat_remap = ssymtab_new( 5 );
                                if( !pat_remap )
                                {
                                    rv = 101;
                                    goto sunvox_proj_load_end;
                                }
                            }
                            if( pat_remap )
                            {
                                ssymtab_iset( pat_cnt, pat_num, pat_remap );
                            }
                        }
                    }
                    if( !( load_flags & SUNVOX_PROJ_LOAD_MERGE ) )
                    {
                        if( s->pat_num == pat_cnt )
                        {
                            s->pat_num = pat_num;
                        }
                    }
                    smem_free( pat_icon ); pat_icon = NULL;
                    smem_free( pat_data ); pat_data = NULL;
                    smem_free( pat_name ); pat_name = NULL;
                    pat_lines = 0;
                    pat_parent_id = 0;
                    pat_parent_id_loaded = false;
                    pat_parent = -1;
                    pat_cnt++;
                    continue;
                    break;
                }
            }
        }
        if( load_modules )
        {
            switch( st->block_id )
            {
                case BID_SFFF: s_flags = st->block_data_int; continue; break;
                case BID_SNAM:
                {
                    int slen = (int)st->block_size;
                    if( slen < 0 ) slen = 0;
                    if( slen > 32 ) slen = 32;
                    smem_copy( s_name, st->block_data, slen );
                    s_name[ slen ] = 0;
                    continue;
                    break;
                }
                case BID_STYP:
                {
                    if( s_flags & PSYNTH_FLAG_EXISTS )
                    {
                        s_module = get_module_handler_by_name( (const char*)st->block_data, s );
                        if( !s_module )
                            slog( "Module type \"%s\" not found\n", st->block_data );
                    }
                    else
                    {
                        s_module = NULL;
                    }
                    continue;
                    break;
                }
                case BID_SFIN: s_finetune = st->block_data_int; continue; break;
                case BID_SREL: s_relative_note = st->block_data_int; continue; break;
                case BID_SXXX: s_x = st->block_data_int; continue; break;
                case BID_SYYY: s_y = st->block_data_int; continue; break;
                case BID_SZZZ: s_z = st->block_data_int; continue; break;
                case BID_SSCL: s_scale = st->block_data_int; continue; break;
                case BID_SVPR: if( ( load_flags & SUNVOX_PROJ_LOAD_WITHOUT_VISUALIZER ) == 0 ) { s_visualizer_pars = st->block_data_int; s_visual_pars_exist = 1; } continue; break;
                case BID_SCOL: smem_copy( s_color, st->block_data, 3 ); continue; break;
                case BID_SMII: s_midi_in_flags = st->block_data_int; continue; break;
                case BID_SMIN: s_midi_out_name = (char*)st->block_data; st->block_data = NULL; continue; break;
                case BID_SMIC: s_midi_out_ch = st->block_data_int; continue; break;
                case BID_SMIB: s_midi_out_bank = st->block_data_int; continue; break;
                case BID_SMIP: s_midi_out_prog = st->block_data_int; continue; break;
                case BID_SLNK: s_links = (int*)st->block_data; st->block_data = NULL; continue; break;
                case BID_SLnK: s_links2 = (int*)st->block_data; st->block_data = NULL; continue; break;
                case BID_CVAL:
                {
                    if( c_num + 1 > smem_get_size( s_ctls ) / sizeof( PS_CTYPE ) )
                    {
                        s_ctls = SMEM_RESIZE2( s_ctls, PS_CTYPE, c_num + 16 );
                        if( !s_ctls ) { rv = 4; loading = false; break; }
                    }
                    if( s_ctls )
                    {
                        s_ctls[ c_num ] = st->block_data_int;
                        c_num++;
                    }
                    continue;
                    break;
                }
                case BID_CMID:
                {
                    s_midi_pars = (uint*)st->block_data;
                    st->block_data = NULL;
                    continue;
                    break;
                }
                case BID_CHNK:
                {
                    chunks_num = st->block_data_int;
                    chunks = SMEM_ZALLOC2( psynth_chunk, chunks_num );
                    if( !chunks ) { rv = 5; loading = false; break; }
                    continue;
                    break;
                }
                case BID_CHNM: chunk_num = st->block_data_int; continue; break;
                case BID_CHDT:
                {
                    chunks[ chunk_num ].data = st->block_data;
                    st->block_data = NULL;
                    continue;
                    break;
                }
                case BID_CHFF:
                {
                    chunks[ chunk_num ].flags = st->block_data_int;
                    continue;
                    break;
                }
                case BID_CHFR:
                {
                    chunks[ chunk_num ].freq = st->block_data_int;
                    continue;
                    break;
                }
                case BID_SEND:
                {
                    int s_num = -1;
                    if( !( s_flags & PSYNTH_FLAG_EXISTS ) )
                    {
                        if( !( load_flags & SUNVOX_PROJ_LOAD_MERGE ) )
                        {
                            s_num = psynth_add_module( -1, psynth_empty, "", 0, 0, 0, 0, s->bpm, s->speed, s->net );
                            if( s_num < 0 ) { rv = 6; loading = false; break; }
                            psynth_remove_module( s_num, s->net );
                            s->net->mods[ s_num ].flags2 = PSYNTH_FLAG2_LAST;
                            s->net->mods[ s_num ].flags = PSYNTH_FLAG_EXISTS;
                        }
                    }
                    else
                    {
                        if( s_cnt == 0 )
                            s_num = 0;
                        else
                        {
                            s_num = psynth_add_module( -1, s_module, s_name, s_flags, s_x, s_y, s_z, s->bpm, s->speed, s->net );
                            psynth_set_flags2( s_num, PSYNTH_FLAG2_JUST_LOADED, 0, s->net );
                        }
                        if( s_num < 0 ) { rv = 7; loading = false; break; }
                        psynth_module* m = &s->net->mods[ s_num ];
                        if( s_cnt != 0 )
                        {
                            if( s_links )
                            {
                                m->input_links = s_links;
                                m->input_links_num = smem_get_size( s_links ) / sizeof( int );
                            }
                            if( s_links2 )
                            {
                                SMEM_OBJARRAY_WRITE_D( (void***)&s_links2_list, s_links2, false, s_num );
                            }
                            if( s_cnt != s_num && s_remap == 0 )
                            {
                                s_remap = ssymtab_new( 5 );
                                if( s_remap == 0 )
                                {
                                    rv = 102;
                                    goto sunvox_proj_load_end;
                                }
                            }
                            if( s_remap )
                            {
                                ssymtab_iset( s_cnt, s_num, s_remap );
                            }
                        }
                        else
                        {
                            s_links0 = s_links;
                            if( s_links2 )
                            {
                                SMEM_OBJARRAY_WRITE_D( (void***)&s_links2_list, s_links2, false, 0 );
                            }
                        }
                        if( ( load_flags & SUNVOX_PROJ_LOAD_MERGE ) && s_cnt == 0 )
                        {
                        }
                        else
                        {
                            m->finetune = s_finetune;
                            m->relative_note = s_relative_note;
                            m->x = s_x;
                            m->y = s_y;
                            m->z = s_z;
                            m->scale = (uint16_t)s_scale;
                            if( s_visual_pars_exist )
                            {
                                m->visualizer_pars = s_visualizer_pars;
                            }
                            smem_copy( &m->color, &s_color, 3 );
                            if( c_num > m->ctls_num )
                                psynth_change_ctls_num( s_num, c_num, s->net );
                            if( s_ctls )
                            {
                                for( uint cc = 0; cc < c_num; cc++ )
                                {
                                    psynth_ctl* c = &m->ctls[ cc ];
                                    if( c->val )
                                        *c->val = s_ctls[ cc ];
                                }
                            }
                            if( s_midi_pars )
                            {
                                uint midi_pars_num = smem_get_size( s_midi_pars ) / ( sizeof( uint ) * 2 );
                                if( midi_pars_num > c_num ) midi_pars_num = c_num;
                                for( uint cc = 0; cc < midi_pars_num; cc++ )
                                {
                                    psynth_set_ctl_midi_in( s_num, cc, s_midi_pars[ cc * 2 + 0 ], s_midi_pars[ cc * 2 + 1 ], s->net );
                                }
                                smem_free( s_midi_pars );
                                s_midi_pars = NULL;
                            }
                            if( chunks )
                            {
                                for( int c = 0; c < chunks_num; c++ )
                                {
                                    if( chunks[ c ].data )
                                    {
                                        psynth_new_chunk( s_num, c, &chunks[ c ], s->net );
                                    }
                                }
                                smem_free( chunks );
                                chunks = NULL;
                            }
                            m->midi_in_flags = s_midi_in_flags;
                            psynth_handle_midi_in_flags( s_num, s->net );
                            psynth_set_midi_prog( s_num, s_midi_out_bank, s_midi_out_prog, s->net );
                            psynth_open_midi_out( s_num, s_midi_out_name, s_midi_out_ch, s->net );
                            psynth_do_command( s_num, PS_CMD_SETUP_FINISHED, s->net );
                        }
                    }
                    s_links = NULL;
                    s_links2 = NULL;
                    s_flags = 0;
                    s_module = NULL;
                    s_scale = 256;
                    s_visual_pars_exist = 0;
                    memset( &s_color, 255, 3 );
                    s_finetune = 0;
                    s_relative_note = 0;
                    smem_free( s_midi_out_name );
                    s_midi_out_name = NULL;
                    s_midi_out_ch = 0;
                    s_midi_out_bank = -1;
                    s_midi_out_prog = -1;
                    s_midi_in_flags = 0;
                    c_num = 0;
                    s_cnt++;
                    continue;
                    break;
                }
            }
        }
    }
    if( load_patterns )
    {
        for( int i = 0; i < s->pats_num; i++ )
        {
            sunvox_pattern_info* pat_info = &s->pats_info[ i ];
            if( pat_info->flags & SUNVOX_PATTERN_INFO_FLAG_JUST_LOADED )
            {
                if( !( load_flags & SUNVOX_PROJ_LOAD_KEEP_JUSTLOADED ) )
                    pat_info->flags &= ~SUNVOX_PATTERN_INFO_FLAG_JUST_LOADED;
                if( pat_info->flags & SUNVOX_PATTERN_INFO_FLAG_CLONE )
                {
                    int parent = pat_info->parent_num;
                    if( pat_remap )
                    {
                        parent = ssymtab_iget( parent, parent, pat_remap );
                        pat_info->parent_num = parent;
                    }
                    if( (unsigned)parent < (unsigned)s->pats_num )
                    {
                        s->pats[ i ] = s->pats[ parent ];
                    }
                    else
                    {
                        slog( "Can't find parent for pattern %d. Will be removed.\n", i );
                        sunvox_remove_pattern( i, s );
                    }
                }
                else
                {
                    sunvox_pattern* pat = s->pats[ i ];
                    if( pat )
                    {
                        if( s_remap )
                        {
                            sunvox_note* sn = pat->data;
                            for( int sn_cnt = 0; sn_cnt < pat->data_xsize * pat->data_ysize; sn_cnt++ )
                            {
                                if( sn->mod > 1 )
                                    sn->mod = ssymtab_iget( sn->mod - 1, sn->mod - 1, s_remap ) + 1;
                                sn++;
                            }
                        }
                    }
                }
                if( s->pats[ i ] == (sunvox_pattern*)1 )
                {
                    slog( "Wrong pattern %d address!!!\n", i );
                    s->pats[ i ] = 0;
                }
            }
        }
        sunvox_check_solo_mode( s );
    }
    if( load_modules )
    {
        for( uint i = 1; i < s->net->mods_num; i++ )
        {
            psynth_module* m = &s->net->mods[ i ];
            if( m->flags == PSYNTH_FLAG_EXISTS && m->flags2 == PSYNTH_FLAG2_LAST )
            {
                m->flags = 0;
                m->flags2 = 0;
            }
            if( ( m->flags & PSYNTH_FLAG_EXISTS ) && ( m->flags2 & PSYNTH_FLAG2_JUST_LOADED ) )
            {
                if( !( load_flags & SUNVOX_PROJ_LOAD_KEEP_JUSTLOADED ) )
                    m->flags2 &= ~PSYNTH_FLAG2_JUST_LOADED;
                if( m->input_links_num && m->input_links )
                {
                    for( uint l = 0; l < (unsigned)m->input_links_num; l++ )
                    {
                        int in = m->input_links[ l ];
                        if( s_remap )
                        {
                            in = ssymtab_iget( in, in, s_remap );
                            m->input_links[ l ] = in;
                        }
                        if( (unsigned)in < (unsigned)s->net->mods_num )
                        {
                            psynth_module* input_mod = &s->net->mods[ in ];
                            if( ( input_mod->flags & PSYNTH_FLAG_EXISTS ) == 0 )
                            {
                                slog( "%d: %s: missing input module %d\n", i, m->name, in );
                                m->input_links[ l ] = 0;
                            }
                            else
                            {
                                int link_slot = -1;
                                if( s_links2_list )
                                {
                                    if( i < smem_get_size( s_links2_list ) / sizeof( int* ) )
                                    {
                                        int* links2 = s_links2_list[ i ];
                                        if( links2 )
                                        {
                                            if( l < smem_get_size( links2 ) / sizeof( int ) )
                                            {
                                                link_slot = links2[ l ];
                                            }
                                        }
                                    }
                                }
                                psynth_add_link( false, in, i, link_slot, s->net );
                            }
                        }
                    }
                }
            }
        }
        if( s_links0 )
        {
            for( size_t l = 0; l < smem_get_size( s_links0 ) / sizeof( int ); l++ )
            {
                int in = s_links0[ l ];
                if( s_remap )
                {
                    in = ssymtab_iget( in, in, s_remap );
                }
                psynth_make_link( 0, in, s->net );
            }
        }
        if( !( load_flags & SUNVOX_PROJ_LOAD_MERGE ) )
        {
            psynth_remove_empty_modules_at_the_end( s->net );
        }
    }
sunvox_proj_load_end:
    sunvox_remove_load_state( st );
#ifdef DEBUG_MESSAGES
    sunvox_print_patterns( s );
#endif
    sunvox_update_icons( s );
    ssymtab_delete( pat_remap );
    ssymtab_delete( s_remap );
    if( s_links2_list )
    {
        for( size_t i = 0; i < smem_get_size( s_links2_list ) / sizeof( int* ); i++ )
        {
            smem_free( s_links2_list[ i ] );
        }
        smem_free( s_links2_list );
    }
    smem_free( s_links0 );
    smem_free( s_ctls );
    if( load_flags & SUNVOX_PROJ_LOAD_MAKE_TIMELINE_STATIC )
    {
        s->flags &= ~SUNVOX_FLAG_STATIC_TIMELINE;
        sunvox_sort_patterns( s );
        s->flags |= SUNVOX_FLAG_STATIC_TIMELINE;
    }
    if( load_flags & SUNVOX_PROJ_LOAD_MERGE )
    {
        SUNVOX_SOUND_STREAM_CONTROL( s, SUNVOX_STREAM_PLAY );
    }
    else
    {
        s->initialized = 1;
    }
    if( rv )
    {
        slog( "sunvox_load_proj_from_fd() error %d\n", rv );
    }
    return rv;
}
int sunvox_load_proj( const char* name, uint load_flags, sunvox_engine* s )
{
    int rv = 0;
    sfs_file f = sfs_open( name, "rb" );
    if( f )
    {
        rv = sunvox_load_proj_from_fd( f, load_flags, s );
        sfs_close( f );
    }
    else
    {
        slog( "Can't open file %s\n", name );
        return -1;
    }
    if( rv == 0 )
    {
        if( s->base_version > SUNVOX_ENGINE_VERSION )
        {
            slog(
                "WARNING: project \"%s\" was created in a newer SunVox v%d.%d.%d.%d, so it may be loaded incorrectly (some data may be lost or broken)!\n",
                name,
                ( s->base_version >> 24 ) & 255,
                ( s->base_version >> 16 ) & 255,
                ( s->base_version >> 8 ) & 255,
                s->base_version & 255
            );
        }
    }
    return rv;
}
bool sunvox_proj_filefmt_supported( sfs_file_fmt fmt )
{
    return
        fmt == SFS_FILE_FMT_SUNVOX ||
        fmt == SFS_FILE_FMT_MIDI ||
        fmt == SFS_FILE_FMT_XM ||
        fmt == SFS_FILE_FMT_MOD;
}
