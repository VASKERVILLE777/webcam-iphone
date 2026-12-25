import CoreMedia
import Foundation
import VideoToolbox

struct EncodedFrame {
    let isKeyframe: Bool
    let microseconds: UInt64
    /// H.264 en formato Annex B; los fotogramas clave incluyen SPS y PPS.
    let data: Data
}

/// Comprime a H.264 por hardware, sin fotogramas B para que no haya retraso.
final class H264Encoder {
    /// Se llama desde un hilo de VideoToolbox, en orden.
    var onFrame: ((EncodedFrame) -> Void)?

    private let lock = NSLock()
    private var keyframeRequested = true

    // Solo se tocan desde la cola de la cámara.
    private var session: VTCompressionSession?
    private var width: Int32 = 0
    private var height: Int32 = 0

    deinit {
        if let session { VTCompressionSessionInvalidate(session) }
    }

    func requestKeyframe() {
        lock.lock()
        keyframeRequested = true
        lock.unlock()
    }

    func encode(_ pixelBuffer: CVPixelBuffer, time: CMTime) {
        let newWidth = Int32(CVPixelBufferGetWidth(pixelBuffer))
        let newHeight = Int32(CVPixelBufferGetHeight(pixelBuffer))
        if session == nil || newWidth != width || newHeight != height {
            makeSession(width: newWidth, height: newHeight)
        }
        guard let session else { return }

        lock.lock()
        let force = keyframeRequested
        keyframeRequested = false
        lock.unlock()

        let options = force ? [kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue] as CFDictionary : nil
        let status = VTCompressionSessionEncodeFrame(
            session, imageBuffer: pixelBuffer, presentationTimeStamp: time, duration: .invalid,
            frameProperties: options, infoFlagsOut: nil
        ) { [weak self] status, _, sampleBuffer in
            guard let self else { return }
            guard status == noErr, let sampleBuffer, let frame = Self.annexB(sampleBuffer) else {
                self.requestKeyframe()
                return
            }
            self.onFrame?(frame)
        }
        if status != noErr {
            // iOS invalida el compresor al volver de segundo plano: se rehace.
            VTCompressionSessionInvalidate(session)
            self.session = nil
            requestKeyframe()
        }
    }

    private func makeSession(width: Int32, height: Int32) {
        if let session {
            VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid)
            VTCompressionSessionInvalidate(session)
        }
        session = nil

        var created: VTCompressionSession?
        let status = VTCompressionSessionCreate(
            allocator: nil, width: width, height: height, codecType: kCMVideoCodecType_H264,
            encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil,
            outputCallback: nil, refcon: nil, compressionSessionOut: &created)
        guard status == noErr, let created else { return }

        let bitsPerSecond = Int(width) * Int(height) >= 1920 * 1080 ? 16_000_000 : 8_000_000
        let properties: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_Baseline_AutoLevel,
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_AverageBitRate: bitsPerSecond,
            kVTCompressionPropertyKey_ExpectedFrameRate: 30,
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: 2,
            kVTCompressionPropertyKey_ColorPrimaries: kCMFormatDescriptionColorPrimaries_ITU_R_709_2,
            kVTCompressionPropertyKey_TransferFunction: kCMFormatDescriptionTransferFunction_ITU_R_709_2,
            kVTCompressionPropertyKey_YCbCrMatrix: kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2,
        ]
        for (key, value) in properties {
            VTSessionSetProperty(created, key: key, value: value as CFTypeRef)
        }
        VTCompressionSessionPrepareToEncodeFrames(created)

        session = created
        self.width = width
        self.height = height
        requestKeyframe()
    }

    /// VideoToolbox separa las unidades con su longitud; aquí se cambian por
    /// códigos de inicio, que es lo que espera el decodificador de la PC.
    private static func annexB(_ sampleBuffer: CMSampleBuffer) -> EncodedFrame? {
        guard CMSampleBufferDataIsReady(sampleBuffer),
              let block = CMSampleBufferGetDataBuffer(sampleBuffer),
              let format = CMSampleBufferGetFormatDescription(sampleBuffer) else { return nil }

        let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false)
            as? [[CFString: Any]]
        let notSync = attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool ?? false

        let startCode = Data([0, 0, 0, 1])
        var output = Data()
        var parameterSetCount = 0
        var lengthSize: Int32 = 4
        guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
            format, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil,
            parameterSetCountOut: &parameterSetCount, nalUnitHeaderLengthOut: &lengthSize) == noErr,
            lengthSize == 4 else { return nil }

        if !notSync {
            for index in 0..<parameterSetCount {
                var pointer: UnsafePointer<UInt8>?
                var size = 0
                guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    format, parameterSetIndex: index, parameterSetPointerOut: &pointer,
                    parameterSetSizeOut: &size, parameterSetCountOut: nil,
                    nalUnitHeaderLengthOut: nil) == noErr, let pointer else { return nil }
                output.append(startCode)
                output.append(pointer, count: size)
            }
        }

        let total = CMBlockBufferGetDataLength(block)
        var bytes = [UInt8](repeating: 0, count: total)
        guard total > 0, CMBlockBufferCopyDataBytes(
            block, atOffset: 0, dataLength: total, destination: &bytes) == noErr else { return nil }

        output.reserveCapacity(output.count + total)
        var offset = 0
        while offset + 4 <= total {
            let size = bytes[offset..<offset + 4].reduce(0) { $0 << 8 | Int($1) }
            offset += 4
            guard size > 0, offset + size <= total else { return nil }
            output.append(startCode)
            output.append(contentsOf: bytes[offset..<offset + size])
            offset += size
        }

        let seconds = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sampleBuffer))
        return EncodedFrame(isKeyframe: !notSync, microseconds: UInt64(max(0, seconds) * 1_000_000), data: output)
    }
}
