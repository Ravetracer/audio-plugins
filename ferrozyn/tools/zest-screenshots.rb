# Zest (Zyn-Fusion UI) screenshot script, run by tools/zest-screenshots.sh as
#   zest --uri osc.udp://... --script <this file with $out prepended>
#
# zest evaluates the file inside its ZRunner (mruby-widget-lib/mrblib/script.rb)
# with a local `sched`; every callback gets the runner. Views are switched
# through the same view_pos keys the QML uses (MainWindow.qml, ZynAddSynth.qml,
# ...), then the whole 1181x659 framebuffer is written with $vg.screenshot.
#
# $out (output folder) and $flag (marker file for the note-on helper) are
# prepended by the shell script.

$delay = 25             # frames between switching a view and taking its shot
$time  = 40             # first event; lets the initial parameter fetch settle
$steps = []

def step(name, &setup)
    $steps << [name, setup]
end

# Sets view_pos keys and rebuilds the view. :part/:kit/:voice default to 0.
def go(run, pos)
    {:part => 0, :kit => 0, :voice => 0}.merge(pos).each do |k, v|
        run.set_view_pos(k, v)
    end
    run.change_view
end

# Highlights exactly one TabButton out of a group of labels, for tab groups
# that keep their own highlight state and do not follow view_pos.
def mark_tab(run, labels, active)
    run.filter_widgets(nil) {|w| w.class == Qml::TabButton && labels.include?(w.label)}.each do |w|
        w.value = (w.label == active)
        w.damage_self
    end
end

def select_bank(run, pattern)
    cols = run.filter_widgets(nil) {|w| w.class == Qml::SelColumn && w.label == "bank"}
    return if cols.empty?
    col = cols[0]
    col.children.each do |ch|
        next if !ch.respond_to?(:label) || ch.label.nil?
        if(ch.label.downcase.include?(pattern))
            ch.value = true
            col.cb(ch)
            return
        end
    end
end

# ---------------------------------------------------------------- main views
step("01-part-settings")      {|r| go(r, :view => :part) }
step("02-browser")            {|r| go(r, :view => :banks); select_bank(r, "collection") }
step("03-mixer")              {|r| go(r, :view => :mixer) }
step("04-kits")               {|r| go(r, :view => :kits) }
step("05-macro-learn")        {|r| go(r, :view => :automate) }
step("06-midi-learn")         {|r| go(r, :view => :midi_learn) }
step("07-effects-system")     {|r| go(r, :view => :effects, :subview => :sysefx)
                                   mark_tab(r, ["system", "insertion", "part insertion"], "system") }
step("08-effects-insertion")  {|r| go(r, :view => :effects, :subview => :insefx)
                                   mark_tab(r, ["system", "insertion", "part insertion"], "insertion") }
step("09-effects-part")       {|r| go(r, :view => :effects, :subview => :prtefx)
                                   mark_tab(r, ["system", "insertion", "part insertion"], "part insertion") }
step("10-about")              {|r| go(r, :view => :about) }
step("11-settings")           {|r| go(r, :view => :settings) }

# ---------------------------------------------------------------- ADDsynth
$add_foot = ["amplitude", "frequency", "filter"]
[[:amplitude, :envelope], [:amplitude, :lfo],
 [:frequency, :envelope], [:frequency, :lfo],
 [:filter,    :envelope], [:filter,    :lfo], [:filter, :filter]].each do |sub, vis|
    step("20-add-global-#{sub}-#{vis}") {|r|
        go(r, :view => :add_synth, :subview => :global, :subsubview => sub, :vis => vis)
        mark_tab(r, $add_foot, sub.to_s)
    }
end
[:amplitude, :frequency, :filter].each do |sub|
    step("21-add-voice1-#{sub}") {|r|
        go(r, :view => :add_synth, :subview => :voice, :subsubview => sub, :vis => :envelope)
        mark_tab(r, $add_foot, sub.to_s)
    }
end
step("22-add-voice1-oscillator")  {|r| go(r, :view => :add_synth, :subview => :oscil) }
step("23-add-voice1-mod-osc")     {|r| go(r, :view => :add_synth, :subview => :modosc) }
step("24-add-voice1-modulation")  {|r| go(r, :view => :add_synth, :subview => :modulate) }
step("25-add-voice-list")         {|r| go(r, :view => :add_synth, :subview => :vce_list) }
step("26-add-resonance")          {|r| go(r, :view => :add_synth, :subview => :resonance) }

# ---------------------------------------------------------------- SUBsynth
# SUB and PAD keep their header tab highlight across view changes; reset it.
$sub_tabs = ["harmonic", "global", "bandwidth"]
$pad_tabs = ["harmonic structure", "oscillator", "envelopes & lfos", "resonance"]
step("30-sub-harmonic")  {|r| go(r, :view => :sub_synth, :subview => :harmonic)
                              mark_tab(r, $sub_tabs, "harmonic") }
[:amplitude, :frequency, :filter].each do |sub|
    step("31-sub-global-#{sub}") {|r|
        go(r, :view => :sub_synth, :subview => :sub_global, :subsubview => sub, :vis => sub)
        mark_tab(r, $add_foot, sub.to_s)
        mark_tab(r, $sub_tabs, "global")
    }
end
step("32-sub-bandwidth") {|r| go(r, :view => :sub_synth, :subview => :bandwidth)
                              mark_tab(r, $sub_tabs, "bandwidth") }

# ---------------------------------------------------------------- PADsynth
step("40-pad-harmonic-structure") {|r| go(r, :view => :pad_synth, :subview => :harmonics)
                                       mark_tab(r, $pad_tabs, "harmonic structure") }
step("41-pad-oscillator")         {|r| go(r, :view => :pad_synth, :subview => :oscil)
                                       mark_tab(r, $pad_tabs, "oscillator") }
[[:amplitude, :envelope], [:amplitude, :lfo], [:frequency, :envelope],
 [:filter, :envelope], [:filter, :filter]].each do |sub, vis|
    step("42-pad-global-#{sub}-#{vis}") {|r|
        go(r, :view => :pad_synth, :subview => :global_pad, :subsubview => sub, :vis => vis)
        mark_tab(r, $add_foot, sub.to_s)
        mark_tab(r, $pad_tabs, "envelopes & lfos")
    }
end
step("43-pad-resonance")          {|r| go(r, :view => :pad_synth, :subview => :resonance)
                                       mark_tab(r, $pad_tabs, "resonance") }

# ---------------------------------------------------------------- filter categories
# The ADDsynth global filter in each category, with the filter response shown.
$filter_cat = "/part0/kit0/adpars/GlobalPar/GlobalFilter/Pcategory"
["analog", "formant", "svf", "moog", "comb"].each_with_index do |name, cat|
    step("50-filter-#{cat}-#{name}") {|r|
        $remote.seti($filter_cat, cat)
        go(r, :view => :add_synth, :subview => :global, :subsubview => :filter, :vis => :filter)
        mark_tab(r, $add_foot, "filter")
    }
end

# ---------------------------------------------------------------- effect panels
# Every effect type in system effect slot 1, one shot each.
["reverb", "echo", "chorus", "phaser", "alienwah", "distortion", "eq",
 "dynfilter", "sympathetic", "reverse"].each_with_index do |name, i|
    step("6#{i}-effect-#{i + 1}-#{name}") {|r|
        $remote.seti("/sysefx0/efftype", i + 1)
        go(r, :view => :effects, :subview => :sysefx)
        mark_tab(r, ["system", "insertion", "part insertion"], "system")
    }
end

# ---------------------------------------------------------------- oscilloscopes
# The shell helper sends a held note-on when the flag file appears.
step("70-add-oscilloscope") {|r|
    File.open($flag, "w") {|f| f.write("on") }
    go(r, :view => :add_synth, :subview => :global, :vis => :oscilloscope)
}
step("71-sub-oscilloscope") {|r| go(r, :view => :sub_synth, :subview => :sub_global, :vis => :oscilloscope) }
step("72-pad-oscilloscope") {|r| go(r, :view => :pad_synth, :subview => :oscilloscope) }
step("73-mixer-playing")    {|r| go(r, :view => :mixer) }

# ---------------------------------------------------------------- schedule
$steps.each do |name, setup|
    sched.active_event [:frame, $time, 0]
    sched.add lambda {|run| setup.call(run) }
    $time += $delay
    sched.active_event [:frame, $time, 0]
    sched.add lambda {|run|
        puts "[zest-screenshots] #{name}"
        run.screenshot("#{$out}/#{name}.png")
    }
    $time += 5
end

$time += 5
sched.active_event [:frame, $time, 0]
sched.add lambda {|run| exit }
