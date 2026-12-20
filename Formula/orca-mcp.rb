class OrcaMcp < Formula
  desc "Open-source MCP server connecting Grok Bot with Orca (stablyai/orca)"
  homepage "https://github.com/apoloss/orca-connector"
  version "0.1.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FOR_AARCH64_APPLE_DARWIN"
    end

    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FOR_X86_64_APPLE_DARWIN"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FOR_X86_64_UNKNOWN_LINUX_GNU"
    end
  end

  def install
    bin.install "orca-mcp"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/orca-mcp --version")
  end
end
