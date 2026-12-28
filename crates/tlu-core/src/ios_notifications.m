#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>

@interface TluNotificationDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation TluNotificationDelegate
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions options))completionHandler {
    if (@available(iOS 14.0, *)) {
        completionHandler(UNNotificationPresentationOptionBanner |
                          UNNotificationPresentationOptionList |
                          UNNotificationPresentationOptionSound);
    } else {
        completionHandler(UNNotificationPresentationOptionAlert |
                          UNNotificationPresentationOptionSound);
    }
}
@end

static TluNotificationDelegate *g_delegate = nil;

static void tlu_ensure_delegate(void) {
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        g_delegate = [[TluNotificationDelegate alloc] init];
        [UNUserNotificationCenter currentNotificationCenter].delegate = g_delegate;
    });
}

void tlu_ios_request_notification_permission(void) {
    tlu_ensure_delegate();
    UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
    UNAuthorizationOptions opts = UNAuthorizationOptionAlert |
                                  UNAuthorizationOptionSound |
                                  UNAuthorizationOptionBadge;
    [center requestAuthorizationWithOptions:opts
                          completionHandler:^(BOOL granted, NSError * _Nullable error) {
                              (void)granted;
                              (void)error;
                          }];
}

void tlu_ios_clear_scheduled_notifications(void) {
    UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
    [center removeAllPendingNotificationRequests];
}

void tlu_ios_schedule_notification(
    const char *identifier_c,
    const char *title_c,
    const char *body_c,
    double trigger_epoch_secs
) {
    if (!identifier_c || !title_c || !body_c) {
        return;
    }
    tlu_ensure_delegate();

    NSTimeInterval now = [[NSDate date] timeIntervalSince1970];
    NSTimeInterval interval = trigger_epoch_secs - now;
    if (interval < 1.0) {
        return;
    }

    NSString *identifier = [NSString stringWithUTF8String:identifier_c];
    NSString *title = [NSString stringWithUTF8String:title_c];
    NSString *body = [NSString stringWithUTF8String:body_c];
    if (!identifier || !title || !body) {
        return;
    }

    UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
    content.title = title;
    content.body = body;
    content.sound = [UNNotificationSound defaultSound];

    UNTimeIntervalNotificationTrigger *trigger =
        [UNTimeIntervalNotificationTrigger triggerWithTimeInterval:interval repeats:NO];

    UNNotificationRequest *request =
        [UNNotificationRequest requestWithIdentifier:identifier
                                             content:content
                                             trigger:trigger];

    [[UNUserNotificationCenter currentNotificationCenter]
        addNotificationRequest:request
         withCompletionHandler:^(NSError * _Nullable error) {
             (void)error;
         }];
}
