public class AVCaptureSession {}
public enum AVMediaType { case video }
public enum AVAuthorizationStatus { case notDetermined, restricted, denied, authorized }
public enum AVCaptureDevice { public static func authorizationStatus(for: AVMediaType) -> AVAuthorizationStatus { .authorized } }
