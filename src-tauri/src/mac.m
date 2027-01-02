#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <ServiceManagement/ServiceManagement.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <time.h>
#import <unistd.h>
#include <string.h>

extern void cc_event(int);
extern void cc_hotkey(int32_t);
extern void cc_painted(uintptr_t);
extern void cc_expected(size_t);
int64_t cc_time(bool continuous) {
    return clock_gettime_nsec_np(continuous ? CLOCK_MONOTONIC : CLOCK_UPTIME_RAW)/1000000;
}
int64_t cc_idle(void) {
    return (int64_t)(CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState,kCGAnyInputEventType)*1000);
}
bool cc_lang(void) {
    @autoreleasepool { return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ru"]; }
}
static void onMain(dispatch_block_t block) {
    if (NSThread.isMainThread) block();
    else dispatch_sync(dispatch_get_main_queue(),block);
}
bool cc_dark(void) {
    __block BOOL dark;
    onMain(^{ dark = [[NSApp.effectiveAppearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameDarkAqua, NSAppearanceNameAqua]] isEqual:NSAppearanceNameDarkAqua]; });
    return dark;
}
static OSStatus shortcut(EventHandlerCallRef handler,EventRef event,void *ctx) {
    EventHotKeyID idKey;
    if (GetEventParameter(event,kEventParamDirectObject,typeEventHotKeyID,NULL,sizeof(idKey),NULL,&idKey)==noErr && idKey.signature=='CClk') {
        cc_hotkey((int32_t)idKey.id);
        return noErr;
    }
    return eventNotHandledErr;
}
static NSWindow *mini;
static void observe(id center, NSString *name,int event) {
    [center addObserverForName:name object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){ cc_event(event); }];
}
void cc_events(void) {
    for (NSWindow *w in NSApp.windows) if ([w.title hasPrefix:@"CarbonClock Mini"]) mini=w;
    NSNotificationCenter *nc=NSWorkspace.sharedWorkspace.notificationCenter;
    observe(nc, NSWorkspaceWillSleepNotification,1);
    observe(nc, NSWorkspaceScreensDidSleepNotification,4);
    observe(nc, NSWorkspaceSessionDidResignActiveNotification,6);
    observe(nc, NSWorkspaceDidWakeNotification,2);
    observe(nc, NSWorkspaceScreensDidWakeNotification,5);
    observe(nc, NSWorkspaceSessionDidBecomeActiveNotification,7);
    observe(NSNotificationCenter.defaultCenter,NSApplicationDidChangeScreenParametersNotification,3);
    observe(NSNotificationCenter.defaultCenter,NSSystemTimeZoneDidChangeNotification,3);
    observe(NSNotificationCenter.defaultCenter,NSSystemClockDidChangeNotification,3);
    observe([NSDistributedNotificationCenter defaultCenter],@"AppleInterfaceThemeChangedNotification",10);
    observe([NSDistributedNotificationCenter defaultCenter],@"com.apple.screenIsLocked",8);
    observe([NSDistributedNotificationCenter defaultCenter],@"com.apple.screenIsUnlocked",9);
    EventTypeSpec spec={kEventClassKeyboard,kEventHotKeyPressed};
    InstallApplicationEventHandler(shortcut,1,&spec,NULL,NULL);
}
// Two registrations may coexist during an atomic profile save. The old
// registration remains valid until the replacement is safely persisted.
static NSMutableDictionary<NSNumber *, NSValue *> *hotKeys;
static UInt32 carbonKey(uint8_t key) {
    static const UInt32 letters[]={kVK_ANSI_A,kVK_ANSI_B,kVK_ANSI_C,kVK_ANSI_D,kVK_ANSI_E,kVK_ANSI_F,kVK_ANSI_G,kVK_ANSI_H,kVK_ANSI_I,kVK_ANSI_J,kVK_ANSI_K,kVK_ANSI_L,kVK_ANSI_M,kVK_ANSI_N,kVK_ANSI_O,kVK_ANSI_P,kVK_ANSI_Q,kVK_ANSI_R,kVK_ANSI_S,kVK_ANSI_T,kVK_ANSI_U,kVK_ANSI_V,kVK_ANSI_W,kVK_ANSI_X,kVK_ANSI_Y,kVK_ANSI_Z};
    static const UInt32 digits[]={kVK_ANSI_0,kVK_ANSI_1,kVK_ANSI_2,kVK_ANSI_3,kVK_ANSI_4,kVK_ANSI_5,kVK_ANSI_6,kVK_ANSI_7,kVK_ANSI_8,kVK_ANSI_9};
    static const UInt32 functions[]={kVK_F1,kVK_F2,kVK_F3,kVK_F4,kVK_F5,kVK_F6,kVK_F7,kVK_F8,kVK_F9,kVK_F10,kVK_F11};
    if(key>='A'&&key<='Z')return letters[key-'A'];
    if(key>='0'&&key<='9')return digits[key-'0'];
    if(key>=0x70&&key<=0x7a)return functions[key-0x70];
    switch(key){
        case 0x08:return kVK_Delete;
        case 0x0d:return kVK_Return;
        case 0x20:return kVK_Space;
        case 0x21:return kVK_PageUp;
        case 0x22:return kVK_PageDown;
        case 0x23:return kVK_End;
        case 0x24:return kVK_Home;
        case 0x25:return kVK_LeftArrow;
        case 0x26:return kVK_UpArrow;
        case 0x27:return kVK_RightArrow;
        case 0x28:return kVK_DownArrow;
        case 0x2d:return kVK_Help;
        case 0x2e:return kVK_ForwardDelete;
        default:return UINT32_MAX;
    }
}
bool cc_key_register(uint8_t modifiers,uint8_t key,uint32_t identifier) {
    UInt32 physical=carbonKey(key);
    if(physical==UINT32_MAX)return false;
    UInt32 mods=(modifiers&1?controlKey:0)|(modifiers&2?optionKey:0)|(modifiers&4?shiftKey:0);
    __block bool ok=false;
    onMain(^{
        if(!hotKeys)hotKeys=[NSMutableDictionary dictionary];
        if(hotKeys[@(identifier)])return;
        EventHotKeyRef ref=NULL;
        EventHotKeyID code={'CClk',identifier};
        if(RegisterEventHotKey(physical,mods,code,GetApplicationEventTarget(),0,&ref)==noErr){
            hotKeys[@(identifier)]=[NSValue valueWithPointer:ref];
            ok=true;
        }
    });
    return ok;
}
bool cc_key_unregister(uint32_t identifier) {
    __block bool ok=false;
    onMain(^{
        NSValue *value=hotKeys[@(identifier)];
        if(!value)return;
        if(UnregisterEventHotKey((EventHotKeyRef)value.pointerValue)==noErr){
            [hotKeys removeObjectForKey:@(identifier)];
            ok=true;
        }
    });
    return ok;
}
int cc_autostart(int enable) {
    __block int result=-1;
    onMain(^{
        SMAppService *service=SMAppService.mainAppService;
        if(enable==1 && service.status!=SMAppServiceStatusEnabled && ![service registerAndReturnError:nil])return;
        if(enable==0 && service.status!=SMAppServiceStatusNotRegistered && ![service unregisterAndReturnError:nil])return;
        if(service.status==SMAppServiceStatusEnabled)result=1;
        else if(service.status==SMAppServiceStatusNotRegistered || service.status==SMAppServiceStatusNotFound)result=0;
    });
    return result;
}
typedef void (^CCFileDone)(char *);
typedef void (^CCFilePresenter)(CCFileDone);
// The caller is a blocking IPC worker. Do not hold the serial main queue
// inside runModal: the timer and tray also synchronously use that queue.
static char *cc_wait_file(CCFilePresenter present) {
    if(NSThread.isMainThread)return NULL;
    __block char *path=NULL;
    dispatch_semaphore_t done=dispatch_semaphore_create(0);
    dispatch_async(dispatch_get_main_queue(), ^{
        present(^(char *p){
            path=p;
            dispatch_semaphore_signal(done);
        });
    });
    dispatch_semaphore_wait(done,DISPATCH_TIME_FOREVER);
    return path;
}
char *cc_file(bool save) {
    return cc_wait_file(^(CCFileDone finish){
        NSSavePanel *panel=save?[NSSavePanel savePanel]:[NSOpenPanel openPanel];
        panel.allowedContentTypes=@[UTTypeJSON];
        if(save)panel.nameFieldStringValue=@"CarbonClock.json";
        [panel beginWithCompletionHandler:^(NSModalResponse reply){
            finish(reply==NSModalResponseOK && [panel.URL.pathExtension.lowercaseString isEqual:@"json"]
                   ? strdup(panel.URL.fileSystemRepresentation) : NULL);
        }];
    });
}
typedef struct {double x,y;} CCPlacement;
void cc_position(bool read,CCPlacement *p) {
    onMain(^{
        if(!mini)return;
        if(read){p->x=mini.frame.origin.x;p->y=mini.frame.origin.y;return;}
        NSScreen *screen=NSScreen.screens.firstObject;
        for(NSScreen *s in NSScreen.screens)if(NSPointInRect(NSMakePoint(p->x,p->y),s.frame))screen=s;
        NSRect r=screen.visibleFrame;
        CGFloat x=isnan(p->x)?NSMinX(r)+16:p->x;
        CGFloat y=isnan(p->x)?NSMaxY(r)-mini.frame.size.height-16:p->y;
        [mini setFrameOrigin:NSMakePoint(MAX(NSMinX(r),MIN(x,NSMaxX(r)-mini.frame.size.width)),
                                         MAX(NSMinY(r),MIN(y,NSMaxY(r)-mini.frame.size.height)))];
    });
}
bool cc_pass(void) {
    __block bool ignores;
    onMain(^{ ignores=mini.ignoresMouseEvents; });
    return ignores;
}

static int64_t deadline,hiddenUntil,held;
static BOOL night,russian,eyeBreak;
static uint32_t breakAccent;
@interface CCWindow:NSWindow
@end
@implementation CCWindow
-(BOOL)canBecomeKeyWindow{return YES;}
-(void)keyDown:(NSEvent *)e {
    if(e.keyCode==53 && !e.isARepeat && !held)held=cc_time(false);
}
-(void)keyUp:(NSEvent *)e {if(e.keyCode==53)held=0;}
-(void)resignKeyWindow {held=0;[super resignKeyWindow];}
-(void)close {_exit(3);}
@end
@interface CCBreak:NSView
@property BOOL pressed;
@end
@implementation CCBreak
-(NSRect)button { return NSMakeRect(NSMidX(self.bounds)-110,NSMidY(self.bounds)-140,220,40); }
-(void)mouseDown:(NSEvent *)e {
    self.pressed=cc_time(false)>=hiddenUntil && NSPointInRect(e.locationInWindow,self.button);
}
-(void)mouseUp:(NSEvent *)e {
    if(self.pressed && NSPointInRect(e.locationInWindow,self.button))_exit(3);
    self.pressed=NO;
}
-(void)text:(NSString *)s at:(CGFloat)y size:(CGFloat)sz {
    NSFont *font=sz>50?[NSFont monospacedDigitSystemFontOfSize:sz weight:NSFontWeightSemibold]:[NSFont systemFontOfSize:sz];
    NSDictionary *attrs=@{NSFontAttributeName:font,NSForegroundColorAttributeName:night?NSColor.whiteColor:NSColor.blackColor};
    NSSize size=[s sizeWithAttributes:attrs];
    [s drawAtPoint:NSMakePoint(NSMidX(self.bounds)-size.width/2,NSMidY(self.bounds)+y-size.height/2) withAttributes:attrs];
}
-(void)drawRect:(NSRect)rect {
    int64_t now=cc_time(false);
    unsigned seconds=(unsigned)(MAX(0,deadline-now+999)/1000);
    [self text:eyeBreak?(russian?@"Отдохни от экрана":@"Rest your eyes"):(russian?@"Перерыв":@"Take a break") at:76 size:22];
    [self text:[NSString stringWithFormat:@"%02u:%02u",seconds/60,seconds%60] at:0 size:72];
    if(held){
        double progress=MIN(1,(now-held)/3000.);
        [self text:[NSString stringWithFormat:russian?@"До выхода %.1f с":@"Exiting in %.1f s",3*(1-progress)] at:-60 size:14];
        NSRect bar=NSMakeRect(NSMidX(self.bounds)-110,NSMidY(self.bounds)-82,220,4);
        [NSColor.grayColor setFill];NSRectFill(bar);
        bar.size.width*=progress;
        [[NSColor colorWithSRGBRed:((breakAccent>>16)&255)/255.0 green:((breakAccent>>8)&255)/255.0 blue:(breakAccent&255)/255.0 alpha:1] setFill];NSRectFill(bar);
    }else [self text:russian?@"Для выхода удерживайте Esc 3 с":@"Hold Esc for 3 seconds to exit" at:-60 size:14];
    if(now>=hiddenUntil){
        [[NSColor colorWithWhite:night?0.18:0.87 alpha:1]setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.button xRadius:6 yRadius:6]fill];
        [self text:russian?@"Закончить отдых":@"End break" at:-120 size:16];
    }
    cc_painted((uintptr_t)(__bridge void *)self);
}
@end
void cc_break(int64_t end,int64_t hide,bool dark,bool ru,bool test,bool eye,uint32_t accent) {
    @autoreleasepool {
        deadline=end;hiddenUntil=hide;night=dark;russian=ru;eyeBreak=eye;breakAccent=accent?accent:(dark?0xf5e44c:0x74561d);
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSMutableArray *windows=[NSMutableArray array];
        NSArray<NSScreen *> *screens=NSScreen.screens;
        cc_expected(test ? MIN(1,screens.count) : screens.count);
        for(NSScreen *screen in screens){
            NSRect r=test?NSMakeRect(60,60,760,480):screen.frame;
            CCWindow *w=[[CCWindow alloc]initWithContentRect:r styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
            w.backgroundColor=[NSColor colorWithWhite:night?0.08:0.94 alpha:1];
            w.contentView=[[CCBreak alloc]initWithFrame:NSMakeRect(0,0,r.size.width,r.size.height)];
            w.collectionBehavior=NSWindowCollectionBehaviorCanJoinAllSpaces|NSWindowCollectionBehaviorFullScreenAuxiliary;
            if(!test)w.level=NSStatusWindowLevel;
            [windows addObject:w];
            [w orderFrontRegardless];
            if(test)break;
        }
        if(!windows.count)_exit(5);
        if(!test){[NSApp activateIgnoringOtherApps:YES];[windows.firstObject makeKeyWindow];}
        [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidChangeScreenParametersNotification object:nil queue:nil usingBlock:^(NSNotification *n){_exit(4);}];
        NSNotificationCenter *workspace=NSWorkspace.sharedWorkspace.notificationCenter;
        for (NSString *name in @[NSWorkspaceWillSleepNotification,NSWorkspaceScreensDidSleepNotification,NSWorkspaceSessionDidResignActiveNotification]) {
            [workspace addObserverForName:name object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){_exit(4);}];
        }
        [NSTimer scheduledTimerWithTimeInterval:0.04 repeats:YES block:^(NSTimer *timer){
            static int64_t last=-1;
            int64_t now=cc_time(false);
            if(held && now-held>=3000)_exit(3);
            int64_t state=held?now:((end-now+999)/1000)*2+(now>=hide);
            if(state!=last)for(NSWindow *w in windows)[w.contentView setNeedsDisplay:YES];
            last=state;
        }];
        [NSApp run];
    }
}
