#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <ServiceManagement/ServiceManagement.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <time.h>
#import <unistd.h>

extern void cc_event(int);
extern void cc_painted(void);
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
        cc_event(4);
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
    observe(nc, NSWorkspaceScreensDidSleepNotification,1);
    observe(nc, NSWorkspaceSessionDidResignActiveNotification,1);
    observe(nc, NSWorkspaceDidWakeNotification,2);
    observe(nc, NSWorkspaceScreensDidWakeNotification,2);
    observe(nc, NSWorkspaceSessionDidBecomeActiveNotification,2);
    observe(NSNotificationCenter.defaultCenter,NSApplicationDidChangeScreenParametersNotification,3);
    observe(NSNotificationCenter.defaultCenter,NSSystemTimeZoneDidChangeNotification,3);
    observe(NSNotificationCenter.defaultCenter,NSSystemClockDidChangeNotification,3);
    observe([NSDistributedNotificationCenter defaultCenter],@"AppleInterfaceThemeChangedNotification",3);
    observe([NSDistributedNotificationCenter defaultCenter],@"com.apple.screenIsLocked",1);
    observe([NSDistributedNotificationCenter defaultCenter],@"com.apple.screenIsUnlocked",2);
    EventTypeSpec spec={kEventClassKeyboard,kEventHotKeyPressed};
    InstallApplicationEventHandler(shortcut,1,&spec,NULL,NULL);
}
bool cc_key(unsigned char key) {
    static EventHotKeyRef current=NULL;
    static const UInt32 codes[]={0,11,8,2,14,3,5,4,34,38,40,37,46,45,31,35,12,15,1,17,32,9,13,7,16,6};
    if(key<'A'||key>'Z')return false;
    __block bool ok=false;
    onMain(^{
        EventHotKeyRef next=NULL;
        EventHotKeyID code={'CClk',key};
        if(RegisterEventHotKey(codes[key-'A'],controlKey|optionKey,code,GetApplicationEventTarget(),0,&next)==noErr){
            if(current)UnregisterEventHotKey(current);
            current=next;
            ok=true;
        }
    });
    return ok;
}
bool cc_autostart(int enable) {
    @autoreleasepool {
        SMAppService *service=SMAppService.mainAppService;
        if(enable==1)[service registerAndReturnError:nil];
        if(enable==0)[service unregisterAndReturnError:nil];
        return service.status==SMAppServiceStatusEnabled;
    }
}
char *cc_file(bool save) {
    __block char *path=NULL;
    onMain(^{
        NSSavePanel *panel=save?[NSSavePanel savePanel]:[NSOpenPanel openPanel];
        panel.allowedContentTypes=@[UTTypeJSON];
        if(save)panel.nameFieldStringValue=@"CarbonClock.json";
        if([panel runModal]==NSModalResponseOK && [panel.URL.pathExtension.lowercaseString isEqual:@"json"])
            path=strdup(panel.URL.fileSystemRepresentation);
    });
    return path;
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
static BOOL night,russian;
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
    [self text:russian?@"Отдохни от экрана":@"Rest your eyes" at:76 size:22];
    [self text:[NSString stringWithFormat:@"%02u:%02u",seconds/60,seconds%60] at:0 size:72];
    if(held){
        double progress=MIN(1,(now-held)/3000.);
        [self text:[NSString stringWithFormat:russian?@"До выхода %.1f с":@"Exiting in %.1f s",3*(1-progress)] at:-60 size:14];
        NSRect bar=NSMakeRect(NSMidX(self.bounds)-110,NSMidY(self.bounds)-82,220,4);
        [NSColor.grayColor setFill];NSRectFill(bar);
        bar.size.width*=progress;
        [(night?NSColor.yellowColor:NSColor.brownColor) setFill];NSRectFill(bar);
    }else [self text:russian?@"Для выхода удерживайте Esc 3 с":@"Hold Esc for 3 seconds to exit" at:-60 size:14];
    if(now>=hiddenUntil){
        [[NSColor colorWithWhite:night?0.18:0.87 alpha:1]setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.button xRadius:6 yRadius:6]fill];
        [self text:russian?@"Закончить отдых":@"End break" at:-120 size:16];
    }
}
@end
void cc_break(int64_t end,int64_t hide,bool dark,bool ru,bool test) {
    @autoreleasepool {
        deadline=end;hiddenUntil=hide;night=dark;russian=ru;
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSMutableArray *windows=[NSMutableArray array];
        for(NSScreen *screen in NSScreen.screens){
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
        if(!windows.count)_exit(3);
        if(!test){[NSApp activateIgnoringOtherApps:YES];[windows.firstObject makeKeyWindow];}
        [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidChangeScreenParametersNotification object:nil queue:nil usingBlock:^(NSNotification *n){_exit(3);}];
        [NSTimer scheduledTimerWithTimeInterval:0.04 repeats:YES block:^(NSTimer *timer){
            static int64_t last=-1;
            int64_t now=cc_time(false);
            if(held && now-held>=3000)_exit(3);
            int64_t state=held?now:((end-now+999)/1000)*2+(now>=hide);
            if(state!=last)for(NSWindow *w in windows)[w.contentView setNeedsDisplay:YES];
            last=state;
            cc_painted();
        }];
        [NSApp run];
    }
}
