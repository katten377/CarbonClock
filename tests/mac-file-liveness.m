// No windows, file dialogs, user data or global hotkeys. Exercise the
// production waiter with a synthetic completion on the very same main queue.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#import "../src-tauri/src/mac.m"

// Stub the Rust callbacks that the included native adapter normally links.
void cc_event(int event){(void)event;}
void cc_hotkey(int32_t id){(void)id;}
void cc_painted(uintptr_t window){(void)window;}
void cc_expected(size_t count){(void)count;}

int main(void) {
    if(cc_wait_file(^(CCFileDone finish){(void)finish;_exit(1);})!=NULL)
        return 1; // main-thread use must fail closed instead of deadlocking
    dispatch_queue_t workers=dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,5*NSEC_PER_SEC),workers,^{
        fputs("Mac async file presenter timed out\n",stderr);
        _exit(1);
    });
    dispatch_async(workers,^{
        char *path=cc_wait_file(^(CCFileDone finish){
            dispatch_assert_queue(dispatch_get_main_queue());
            dispatch_async(dispatch_get_main_queue(), ^{ finish(strdup("synthetic.json")); });
        });
        if(!path || strcmp(path,"synthetic.json")!=0)_exit(1);
        free(path);
        if(cc_wait_file(^(CCFileDone finish){
            dispatch_assert_queue(dispatch_get_main_queue());
            dispatch_async(dispatch_get_main_queue(), ^{ finish(NULL); });
        })!=NULL)_exit(1);
        fputs("Mac async file presenter: path and cancellation passed\n",stderr);
        _exit(0);
    });
    dispatch_main();
}
