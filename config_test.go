package main

import (
	"testing"
	"time"
)

func TestBuildChain(t *testing.T) {
	cases := []struct {
		name    string
		ec      effectiveConfig
		want    int
		wantErr bool
	}{
		{"单 NTP 源", effectiveConfig{Source: "ntp", NTPServer: "a:123"}, 1, false},
		{"单 HTTP 源", effectiveConfig{Source: "http", HTTPURL: "http://x/time"}, 1, false},
		{"主备链", effectiveConfig{Chain: "ntp:a:123,http://b/time"}, 2, false},
		{"链格式错误", effectiveConfig{Chain: "foo:bar"}, 0, true},
		{"未知源类型", effectiveConfig{Source: "x"}, 0, true},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			ch, err := buildChain(c.ec)
			if c.wantErr {
				if err == nil {
					t.Fatal("期望返回错误，但成功了")
				}
				return
			}
			if err != nil {
				t.Fatalf("意外错误: %v", err)
			}
			if len(ch) != c.want {
				t.Errorf("源数量=%d，期望 %d", len(ch), c.want)
			}
		})
	}
}

// TestBuildChainTargets 校验链中每项解析出的类型与目标，防止“数量对但内容错”的回归
// （曾因首个冒号切分把裸 URL http://x/time 错切成 target="//x/time"）。
func TestBuildChainTargets(t *testing.T) {
	cases := []struct {
		name       string
		chain      string
		wantKinds  []string
		wantTarget []string
	}{
		{"大写 HTTP URL 容错", "HTTP://b:8099/time", []string{"http"}, []string{"http://b:8099/time"}},
		{"大写 ntp:// 容错", "NTP://a:123", []string{"ntp"}, []string{"a:123"}},
		{"裸 HTTP URL", "http://b:8099/time", []string{"http"}, []string{"http://b:8099/time"}},
		{"裸 HTTPS URL", "https://b/time", []string{"http"}, []string{"https://b/time"}},
		{"ntp:// 写法", "ntp://a:123", []string{"ntp"}, []string{"a:123"}},
		{"传统 ntp: 写法", "ntp:a:123", []string{"ntp"}, []string{"a:123"}},
		{"传统 http:完整URL 写法", "http:http://b/time", []string{"http"}, []string{"http://b/time"}},
		{"http: 缺协议头自动补全", "http:b/time", []string{"http"}, []string{"http://b/time"}},
		{"混合链", "ntp://a:123,http://b/time,https://c/time",
			[]string{"ntp", "http", "http"}, []string{"a:123", "http://b/time", "https://c/time"}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			ch, err := buildChain(effectiveConfig{Chain: c.chain})
			if err != nil {
				t.Fatalf("意外错误: %v", err)
			}
			if len(ch) != len(c.wantKinds) {
				t.Fatalf("源数量=%d，期望 %d", len(ch), len(c.wantKinds))
			}
			for i, s := range ch {
				if s.kind != c.wantKinds[i] || s.target != c.wantTarget[i] {
					t.Errorf("第%d项 = {%s %s}，期望 {%s %s}", i+1, s.kind, s.target, c.wantKinds[i], c.wantTarget[i])
				}
			}
		})
	}
}

// TestValidateConfig 校验启动预检：非法 strategy/http-method/hook-events/阈值关系 均应拦截。
func TestValidateConfig(t *testing.T) {
	cases := []struct {
		name    string
		ec      effectiveConfig
		wantErr bool
	}{
		{"默认合法", effectiveConfig{Source: "ntp", Strategy: "fallback", HookEvents: "synced,failed,rejected"}, false},
		{"合法 best+post+空事件", effectiveConfig{Source: "http", HTTPURL: "http://x/time", Strategy: "best", HTTPMethod: "post", HookEvents: ""}, false},
		{"合法链", effectiveConfig{Chain: "ntp://a:123,https://b/time", Strategy: "fallback"}, false},
		{"非法策略", effectiveConfig{Source: "ntp", Strategy: "fastest"}, true},
		{"非法HTTP方法", effectiveConfig{Source: "http", HTTPURL: "http://x", Strategy: "fallback", HTTPMethod: "pst"}, true},
		{"非法钩子事件", effectiveConfig{Source: "ntp", Strategy: "fallback", HookEvents: "synced,boom"}, true},
		{"阈值关系矛盾", effectiveConfig{Source: "ntp", Strategy: "fallback", MinOffset: 5000, MaxOffset: 1000}, true},
		{"阈值关系正常", effectiveConfig{Source: "ntp", Strategy: "fallback", MinOffset: 500, MaxOffset: 5000}, false},
		{"未知时间源", effectiveConfig{Source: "gps", Strategy: "fallback"}, true},
		{"链格式错误", effectiveConfig{Chain: "foo:bar", Strategy: "fallback"}, true},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			err := validateConfig(c.ec)
			if c.wantErr && err == nil {
				t.Errorf("期望校验失败，实际通过")
			}
			if !c.wantErr && err != nil {
				t.Errorf("期望通过，实际错误: %v", err)
			}
		})
	}
}

// TestOffsetDecision 根据绝对偏移返回处置决定。
func TestOffsetDecision(t *testing.T) {
	cases := []struct {
		abs   time.Duration
		minMs int64
		maxMs int64
		want  string
	}{
		{time.Second, 0, 0, "apply"},
		{500 * time.Millisecond, 1000, 0, "skip"},
		{2 * time.Hour, 0, 3600000, "reject"},
		{time.Hour, 0, 3600000, "apply"},
		{2 * time.Hour, 0, 0, "apply"},
	}
	for _, c := range cases {
		if got := offsetDecision(c.abs, c.minMs, c.maxMs); got != c.want {
			t.Errorf("offsetDecision(%v,%d,%d)=%s，期望 %s", c.abs, c.minMs, c.maxMs, got, c.want)
		}
	}
}

// TestResolveConfigBoolFlagsOverride 验证显式 -check=false / -quiet=false 能覆盖配置文件中的 true
// （旧实现硬编码 ec.Check = true，导致布尔 flag 的 false 值永远无法生效）。
func TestResolveConfigBoolFlagsOverride(t *testing.T) {
	origCheck, origQuiet, origSet := check, quiet, cliSetFlags
	t.Cleanup(func() { check, quiet, cliSetFlags = origCheck, origQuiet, origSet })

	f := false
	check = &f
	quiet = &f
	cliSetFlags = map[string]bool{"check": true, "quiet": true}

	ec := resolveConfig()
	if ec.Check {
		t.Error("-check=false 应覆盖 Check 为 false")
	}
	if ec.Quiet {
		t.Error("-quiet=false 应覆盖 Quiet 为 false")
	}
}
