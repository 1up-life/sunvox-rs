/*
    file.cpp - file management (thread-safe open/close)
    This file is part of the SunDog engine.
    Copyright (C) 2004 - 2025 Alexander Zolotov <nightradio@gmail.com>
    WarmPlace.ru
*/

#include "sundog.h"
#if HEAPSIZE <= 16
    #define VIRT_FILE_DATA_SIZE_STEP (8*1024)
#else
    #define VIRT_FILE_DATA_SIZE_STEP (32*1024)
#endif

sfs_fd_struct* g_sfs_fd[ SFS_MAX_DESCRIPTORS ] = { 0 };
smutex g_sfs_mutex;

//

int sfs_global_init() { return smutex_init(&g_sfs_mutex, 0); }
int sfs_global_deinit() { return smutex_destroy(&g_sfs_mutex); }
sfs_file sfs_open(sundog_engine*, const char*, const char*) { return 0; }
int64_t sfs_get_file_size(const char*, int* err) { if (err) *err = -1; return 0; }
char* sfs_get_filename_path( const char* filename )
{
    char* rv = SMEM_STRDUP( filename );
    if( !rv ) return NULL;
    for( int i = (int)smem_strlen( rv ) - 1; i >= 0; i-- )
    {
        if( rv[ i ] == '/' )
        {
            rv[ i + 1 ] = 0;
            break;
        }
    }
    return rv;
}

const char* sfs_get_filename_without_dir( const char* filename )
{
    int p = (int)smem_strlen( filename ) - 1;
    while( p >= 0 )
    {
        char c = filename[ p ];
        if( c == '/' || c == '\\' ) break;
        p--;
    }
    p++;
    return filename + p;
}

const char* sfs_get_filename_extension( const char* filename )
{
    int p = (int)smem_strlen( filename ) - 1;
    while( p >= 0 )
    {
        char c = filename[ p ];
        if( c == '.' ) break;
        p--;
    }
    p++;
    return filename + p;
}

sfs_fd_type sfs_get_type( sfs_file f )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        return g_sfs_fd[ f ]->type;
    }
    else
    {
        return SFS_FILE_NORMAL;
    }
}

void* sfs_get_data( sfs_file f )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        return g_sfs_fd[ f ]->virt_file_data;
    }
    else
    {
        return nullptr;
    }
}

size_t sfs_get_data_size( sfs_file f )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->type == SFS_FILE_IN_MEMORY )
            return g_sfs_fd[ f ]->virt_file_size;
        else
            return sfs_get_file_size( g_sfs_fd[ f ]->filename );
    }
    else
    {
        return 0;
    }
}

void sfs_set_user_data( sfs_file f, size_t user_data )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        g_sfs_fd[ f ]->user_data = user_data;
    }
}

size_t sfs_get_user_data( sfs_file f )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        return g_sfs_fd[ f ]->user_data;
    }
    else
    {
        return 0;
    }
}

sfs_file sfs_open_in_memory( sundog_engine* sd, void* data, size_t size )
{
    int a;

    smutex_lock( &g_sfs_mutex );

    for( a = 0; a < SFS_MAX_DESCRIPTORS; a++ ) if( g_sfs_fd[ a ] == 0 ) break;
    if( a == SFS_MAX_DESCRIPTORS )
    {
        smutex_unlock( &g_sfs_mutex );
        return 0; //No free descriptors
    }
    //Create new descriptor:
    g_sfs_fd[ a ] = SMEM_ALLOC2( sfs_fd_struct, 1 );

    smutex_unlock( &g_sfs_mutex );

    smem_clear( g_sfs_fd[ a ], sizeof( sfs_fd_struct ) );

    g_sfs_fd[ a ]->sd = sd;
    g_sfs_fd[ a ]->type = SFS_FILE_IN_MEMORY;
    g_sfs_fd[ a ]->virt_file_data = (int8_t*)data;
    if( data && size == 0 ) size = smem_get_size( data );
    g_sfs_fd[ a ]->virt_file_size = size;

    return a + 1;
}

int sfs_close( sfs_file f )
{
    int retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->filename ) smem_free( g_sfs_fd[ f ]->filename );
        if( g_sfs_fd[ f ]->f )
        {
            //Close standard file:
            retval = (int)fclose( (FILE*)g_sfs_fd[ f ]->f );
        }
        if( g_sfs_fd[ f ]->virt_file_data_autofree )
            smem_free( g_sfs_fd[ f ]->virt_file_data );
        smem_free( g_sfs_fd[ f ] );
        g_sfs_fd[ f ] = 0;
    }
    return retval;
}

void sfs_rewind( sfs_file f )
{
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            fseek( (FILE*)g_sfs_fd[ f ]->f, 0, 0 );
        }
        else
        {
            g_sfs_fd[ f ]->virt_file_ptr = 0;
        }
    }
}

int sfs_getc( sfs_file f )
{
    int retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            retval = getc( (FILE*)g_sfs_fd[ f ]->f );
        }
        else
        {
            if( g_sfs_fd[ f ]->virt_file_ptr < g_sfs_fd[ f ]->virt_file_size )
            {
                retval = (int)( (uint8_t)g_sfs_fd[ f ]->virt_file_data[ g_sfs_fd[ f ]->virt_file_ptr ] );
                g_sfs_fd[ f ]->virt_file_ptr++;
            }
            else
            {
                retval = -1;
            }
        }
    }
    return retval;
}

int64_t sfs_tell( sfs_file f )
{
    int64_t retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
#if defined(OS_WIN) && !defined(OS_WINCE)
            retval = _ftelli64( (FILE*)g_sfs_fd[ f ]->f );
#else
            retval = ftell( (FILE*)g_sfs_fd[ f ]->f );
#endif
        }
        else
        {
            retval = g_sfs_fd[ f ]->virt_file_ptr;
        }
    }
    return retval;
}

int sfs_seek( sfs_file f, int64_t offset, int access )
{
    int retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
#if defined(OS_WIN) && !defined(OS_WINCE)
            retval = _fseeki64( (FILE*)g_sfs_fd[ f ]->f, offset, access );
#else
            retval = fseek( (FILE*)g_sfs_fd[ f ]->f, offset, access );
#endif
        }
        else
        {
            if( access == 0 ) g_sfs_fd[ f ]->virt_file_ptr = offset;
            if( access == 1 ) g_sfs_fd[ f ]->virt_file_ptr += offset;
            if( access == 2 ) g_sfs_fd[ f ]->virt_file_ptr = g_sfs_fd[ f ]->virt_file_size + offset;
        }
    }
    return retval;
}

int sfs_eof( sfs_file f )
{
    int retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            retval = feof( (FILE*)g_sfs_fd[ f ]->f );
        }
        else
        {
            if( g_sfs_fd[ f ]->virt_file_ptr >= g_sfs_fd[ f ]->virt_file_size ) retval = 1;
        }
    }
    return retval;
}

int sfs_flush( sfs_file f )
{
    int retval = 0;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            retval = fflush( (FILE*)g_sfs_fd[ f ]->f );
        }
    }
    return retval;
}

size_t sfs_read( void* ptr, size_t el_size, size_t elements, sfs_file f )
{
    size_t retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            retval = fread( ptr, el_size, elements, (FILE*)g_sfs_fd[ f ]->f );
        }
        else
        {
            if( g_sfs_fd[ f ]->virt_file_data )
            {
                size_t size = el_size * elements;
                if( g_sfs_fd[ f ]->virt_file_ptr + size > g_sfs_fd[ f ]->virt_file_size )
                    size = g_sfs_fd[ f ]->virt_file_size - g_sfs_fd[ f ]->virt_file_ptr;
                if( (signed)size < 0 ) size = 0;
                if( (signed)size > 0 )
                    smem_copy( ptr, g_sfs_fd[ f ]->virt_file_data + g_sfs_fd[ f ]->virt_file_ptr, size );
                g_sfs_fd[ f ]->virt_file_ptr += size;
                retval = size / el_size;
            }
        }
    }
    return retval;
}

size_t sfs_write( const void* ptr, size_t el_size, size_t elements, sfs_file f )
{
    size_t retval = 0;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            retval = fwrite( ptr, el_size, elements, (FILE*)g_sfs_fd[ f ]->f );
#ifndef OS_WINCE
            if( retval != elements )
            {
                slog( "fwrite( %d, %d, %d ) error: %s\n", (int)el_size, (int)elements, (int)f, strerror( errno ) );
            }
#endif
        }
        else
        {
            if( g_sfs_fd[ f ]->virt_file_data )
            {
                size_t size = el_size * elements;
                size_t new_size = g_sfs_fd[ f ]->virt_file_ptr + size;
                if( new_size > g_sfs_fd[ f ]->virt_file_size )
                {
                    if( g_sfs_fd[ f ]->type == SFS_FILE_IN_MEMORY )
                    {
                        size_t real_size = smem_get_size( g_sfs_fd[ f ]->virt_file_data );
                        if( new_size > real_size ) g_sfs_fd[ f ]->virt_file_data = SMEM_RESIZE2( g_sfs_fd[ f ]->virt_file_data, int8_t, new_size + VIRT_FILE_DATA_SIZE_STEP );
                        if( !g_sfs_fd[ f ]->virt_file_data )
                            size = 0;
                        g_sfs_fd[ f ]->virt_file_size = new_size;
                    }
                    else
                    {
                        size = g_sfs_fd[ f ]->virt_file_size - g_sfs_fd[ f ]->virt_file_ptr;
                    }
                }
                if( (signed)size > 0 )
                    smem_copy( g_sfs_fd[ f ]->virt_file_data + g_sfs_fd[ f ]->virt_file_ptr, ptr, size );
                g_sfs_fd[ f ]->virt_file_ptr += size;
                retval = size / el_size;
            }
        }
    }
    return retval;
}

int sfs_write_varlen_uint32( uint32_t v, sfs_file f )
{
    uint8_t buf[ 5 ];
    int buf_len = 0;
    buf_len = write_varlen_uint32( buf, v );
    int written = sfs_write( buf, 1, buf_len, f );
    if( written != buf_len ) return -written;
    return written;
}

uint32_t sfs_read_varlen_uint32( int* len, sfs_file f )
{
    uint32_t rv = 0;
    int offset = 0;
    int l = 0;
    while( 1 )
    {
        int v = sfs_getc( f );
        if( v < 0 ) { l = 0; break; }
        l++;
        rv |= (uint32_t)( v & 127 ) << offset;
        if( v <= 127 ) break;
        offset += 7;
    }
    if( len ) *len = l;
    return rv;
}

int sfs_putc( int val, sfs_file f )
{
    int rv = -1;
    f--;
    if( (unsigned)f < SFS_MAX_DESCRIPTORS && g_sfs_fd[ f ] )
    {
        if( g_sfs_fd[ f ]->f && g_sfs_fd[ f ]->type == SFS_FILE_NORMAL )
        {
            //Standard file:
            rv = fputc( val, (FILE*)g_sfs_fd[ f ]->f );
        }
        else
        {
            if( g_sfs_fd[ f ]->virt_file_data )
            {
                if( g_sfs_fd[ f ]->virt_file_ptr < g_sfs_fd[ f ]->virt_file_size )
                {
                    g_sfs_fd[ f ]->virt_file_data[ g_sfs_fd[ f ]->virt_file_ptr ] = (int8_t)val;
                    g_sfs_fd[ f ]->virt_file_ptr++;
                    rv = val;
                }
                else
                {
                    if( g_sfs_fd[ f ]->type == SFS_FILE_IN_MEMORY )
                    {
                        size_t new_size = g_sfs_fd[ f ]->virt_file_ptr + 1;
                        size_t real_size = smem_get_size( g_sfs_fd[ f ]->virt_file_data );
                        if( new_size > real_size ) g_sfs_fd[ f ]->virt_file_data = SMEM_RESIZE2( g_sfs_fd[ f ]->virt_file_data, int8_t, new_size + VIRT_FILE_DATA_SIZE_STEP );
                        if( g_sfs_fd[ f ]->virt_file_data )
                        {
                            g_sfs_fd[ f ]->virt_file_data[ g_sfs_fd[ f ]->virt_file_ptr ] = (int8_t)val;
                            g_sfs_fd[ f ]->virt_file_ptr++;
                            g_sfs_fd[ f ]->virt_file_size = new_size;
                            rv = val;
                        }
                    }
                }
            }
        }
    }
    return rv;
}
