# Môi trường build: Ubuntu 22.04, bản cũ nhất app hỗ trợ. File build ở đây chạy được trên mọi bản mới hơn.
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential cmake ninja-build pkg-config git curl ca-certificates gnupg dpkg-dev file \
      libpulse-dev libfontconfig1-dev libvulkan-dev libclang-dev libssl-dev
# Ubuntu 22.04 không có glslc, và header Vulkan của nó quá cũ cho ggml.
RUN curl -fsSL https://packages.lunarg.com/lunarg-signing-key-pub.asc | gpg --dearmor -o /usr/share/keyrings/lunarg.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/lunarg.gpg] https://packages.lunarg.com/vulkan jammy main" > /etc/apt/sources.list.d/lunarg.list \
 && apt-get update && apt-get install -y --no-install-recommends shaderc vulkan-headers spirv-headers
# Bản ONNX Runtime dựng sẵn của crate `ort` cần glibc 2.38. Bản của Microsoft chỉ cần 2.28.
RUN curl -fsSL -o /tmp/ort.tgz https://github.com/microsoft/onnxruntime/releases/download/v1.31.1/onnxruntime-linux-x64-1.31.1.tgz \
 && echo "c849e36a1ef3e22d4ff217b9d1ce4a3cf5b9467b975610913ae959ad5b16bdc9  /tmp/ort.tgz" | sha256sum -c \
 && mkdir /opt/ort && tar xzf /tmp/ort.tgz -C /opt/ort --strip-components=1 && rm /tmp/ort.tgz
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0
ENV ORT_LIB_LOCATION=/opt/ort/lib ORT_PREFER_DYNAMIC_LINK=1
