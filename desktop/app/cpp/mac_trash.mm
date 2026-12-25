// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Moving a file to the Trash on macOS. Finder's own call: it picks the Trash
// of the file's drive and remembers where the file was, for Put Back.

#import <Foundation/Foundation.h>

#include <cstdint>
#include <cstring>

// 0 when the file is in the Trash, 1 when its drive has none, -1 for any
// other reason. The file stays unless it's 0. Matches mac/shell.rs.
extern "C" int32_t nl_mac_trash_file(const char *path)
{
    @autoreleasepool {
        NSString *name = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:path
                                                                                     length:strlen(path)];
        if (name.length == 0)
            return -1;
        NSError *error = nil;
        if ([[NSFileManager defaultManager] trashItemAtURL:[NSURL fileURLWithPath:name isDirectory:NO]
                                          resultingItemURL:nil
                                                     error:&error])
            return 0;
        return [error.domain isEqualToString:NSCocoaErrorDomain] && error.code == NSFeatureUnsupportedError ? 1 : -1;
    }
}
