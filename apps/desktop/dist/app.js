// Maritime Route Processor — Windows Desktop Frontend (Tauri v2 + Global API)
(() => {
  const invoke = window.__TAURI__?.core?.invoke;

  const state = {
    fileName: null,
    xmlContent: null,
    criterionMode: "longitude", // "longitude" | "latitude" | "distance"
    data: null,                 // DesktopProcessResponse
    selectedWpId: null,
    samplePath: null,
    map: {
      scale: 1,
      offsetX: 0,
      offsetY: 0,
      dragging: false,
      lastX: 0,
      lastY: 0,
      screenPoints: [],
      bounds: null,
    },
  };

  // DOM References
  const $ = (id) => document.getElementById(id);
  const elFilePill = $("filePill");
  const elFileName = $("fileNameLabel");
  const elStatus = $("statusBox");
  const elCanvas = $("routeCanvas");
  const ctx = elCanvas.getContext("2d");
  const elTooltip = $("mapTooltip");
  const elMapEmpty = $("mapEmpty");

  function setStatus(msg, kind = "") {
    elStatus.textContent = msg;
    elStatus.className = "status-box" + (kind ? ` ${kind}` : "");
  }

  function buildConfig() {
    const step = Math.max(0.1, parseFloat($("inputStep").value) || 5.0);
    let criterion;
    if (state.criterionMode === "longitude") {
      criterion = { LongitudeDeg: step };
    } else if (state.criterionMode === "latitude") {
      criterion = { LatitudeDeg: step };
    } else {
      criterion = { DistanceNm: step };
    }

    const speedVal = parseFloat($("inputSpeed").value);
    return {
      criterion,
      min_leg_distance_nm: Math.max(0, parseFloat($("inputMinLeg").value) || 0),
      only_orthodrome: $("chkOnlyGc").checked,
      subdivide_long_rl: $("chkLongRl").checked,
      rl_max_leg_distance_nm: Math.max(50, parseFloat($("inputRlMax").value) || 400),
      rl_target_leg_distance_nm: Math.max(50, parseFloat($("inputRlTarget").value) || 300),
      insert_vertex: $("chkVertex").checked,
      min_point_gap_nm: Math.max(0.1, parseFloat($("inputGap").value) || 5.0),
      service_speed_knots: Number.isFinite(speedVal) && speedVal > 0 ? speedVal : null,
    };
  }

  function buildJrcOptions() {
    const xtd = Math.max(0.01, parseFloat($("jrcXtd").value) || 0.10);
    return {
      default_port_xtd_nm: xtd,
      default_stbd_xtd_nm: xtd,
      default_arrival_radius_nm: Math.max(0.01, parseFloat($("jrcArrRad").value) || 0.50),
      default_speed_knots: Math.max(0.5, parseFloat($("jrcSpeed").value) || 10.5),
      default_rot_deg_per_min: Math.max(0.1, parseFloat($("jrcRot").value) || 5.50),
      default_turn_radius_nm: Math.max(0.05, parseFloat($("jrcTurnRad").value) || 2.50),
      time_zone: ($("jrcTz").value || "00:00").trim(),
      time_zone_hemi: "E",
      max_wp_name_len: 32,
    };
  }

  function buildFurunoOptions() {
    const now = new Date();
    return {
      max_power: 100,
      speed_max_knots: Math.max(1, parseFloat($("furMaxSpeed").value) || 20.0),
      speed_min_knots: 0.0,
      default_speed_knots: Math.max(0.5, parseFloat($("furSpeed").value) || 10.0),
      default_turn_radius_nm: Math.max(0.1, parseFloat($("furTurnRad").value) || 0.2),
      default_channel_limit_m: Math.max(10, parseInt($("furChnLimit").value, 10) || 500),
      fixed_wp_name_len: 8,
      etd_year: now.getFullYear(),
      etd_month: now.getMonth() + 1,
      etd_day: now.getDate(),
      etd_hour: now.getHours(),
      etd_minute: now.getMinutes(),
    };
  }

  async function processCurrentRoute(resetView = false) {
    if (!state.xmlContent || !invoke) return;
    try {
      setStatus("Đang tính toán WGS84 & chia chặng...");
      const res = await invoke("process_rtz_desktop", {
        xmlContent: state.xmlContent,
        config: buildConfig(),
        jrcOptions: buildJrcOptions(),
        furunoOptions: buildFurunoOptions(),
      });
      state.data = res;
      $("btnExportJrc").disabled = false;
      $("btnExportFuruno").disabled = false;
      $("btnExportRtz").disabled = false;
      $("btnExportXlsx").disabled = false;
      renderAll(resetView);
      setStatus(
        `Đã xử lý ${res.comparison.subdivided_route.waypoints.length} WP (+${res.comparison.added_waypoints_count} WP mới).`,
        "ok"
      );
    } catch (err) {
      setStatus(`Lỗi xử lý tuyến: ${err}`, "err");
    }
  }

  function loadRtzPayload(payload) {
    if (!payload) return;
    state.fileName = payload.file_name;
    state.xmlContent = payload.xml_content;
    state.selectedWpId = null;
    elFileName.textContent = payload.file_name;
    elFilePill.classList.add("loaded");
    processCurrentRoute(true);
  }

  // Rendering
  function renderAll(resetView) {
    if (!state.data) return;
    const { comparison: cmp, warnings, jrc_preview, furuno_preview, rtz_preview } = state.data;

    // KPIs
    $("kpiWps").textContent = `${cmp.original_route.waypoints.length} → ${cmp.subdivided_route.waypoints.length}`;
    $("kpiWpsSub").textContent = `+${cmp.added_waypoints_count} WP chèn mới`;
    $("kpiOrigDist").textContent = `${cmp.original_total_nm.toFixed(2)} NM`;
    $("kpiRouteName").textContent = `${cmp.original_route.name} (RTZ v${cmp.original_route.version})`;
    $("kpiSubDist").textContent = `${cmp.subdivided_total_nm.toFixed(2)} NM`;
    $("kpiExtra").textContent = `+${cmp.extra_distance_nm.toFixed(3)} NM`;
    const etaStr =
      cmp.extra_time_hours != null
        ? `+${cmp.extra_distance_percent.toFixed(4)}% • +${cmp.extra_time_hours.toFixed(2)} giờ`
        : `+${cmp.extra_distance_percent.toFixed(4)}%`;
    $("kpiEta").textContent = etaStr;

    const vtxCount = cmp.vertices_on_route.length;
    $("kpiAlerts").textContent = `${vtxCount} VTX / ${warnings.length} CB`;
    $("kpiAlertsSub").textContent =
      warnings.length > 0 ? "Kiểm tra tab Cảnh báo an toàn" : "Không có lỗi hình học";

    const warnBadge = $("warnBadge");
    warnBadge.textContent = String(warnings.length);
    warnBadge.classList.toggle("has-warn", warnings.length > 0);

    // Table, Warnings, Previews
    renderTable();
    renderWarnings(warnings);
    $("jrcPreviewText").textContent = jrc_preview;
    $("furunoPreviewText").textContent = furuno_preview;
    $("rtzPreviewText").textContent = rtz_preview;

    elMapEmpty.style.display = "none";
    if (resetView) {
      fitMapToRoute();
    } else {
      drawMap();
    }
  }

  function renderTable() {
    if (!state.data) return;
    const { comparison: cmp, formatted_coords } = state.data;
    const wps = cmp.subdivided_route.waypoints;
    const legs = cmp.subdivided_legs;
    const query = ($("searchWp").value || "").trim().toLowerCase();
    const filterType = $("filterWpType").value;

    const coordMap = new Map(formatted_coords.map((c) => [c.id, c]));
    const rows = [];

    for (let i = 0; i < wps.length; i++) {
      const wp = wps[i];
      const leg = i > 0 ? legs[i - 1] : null;

      if (filterType === "generated" && !wp.is_generated && !wp.is_vertex) continue;
      if (filterType === "named" && !wp.name) continue;
      if (query) {
        const hay = `${i} ${wp.id} ${wp.name}`.toLowerCase();
        if (!hay.includes(query)) continue;
      }

      const fmt = coordMap.get(wp.id);
      const rowClasses = [];
      if (wp.is_vertex) rowClasses.push("row-vertex");
      else if (wp.is_generated) rowClasses.push("row-generated");
      if (state.selectedWpId === wp.id) rowClasses.push("row-selected");

      const legCode = i === 0 ? "—" : wp.leg.geometry_type === "Orthodrome" ? "GC" : "RL";
      const legTag =
        i === 0
          ? "—"
          : `<span class="tag ${legCode === "GC" ? "tag-gc" : "tag-rl"}">${legCode}</span>`;

      const note = wp.is_vertex
        ? '<span class="tag tag-vtx">VERTEX</span>'
        : wp.is_generated
        ? '<span class="tag tag-gen">GC→RL</span>'
        : leg?.crosses_antimeridian
        ? '<span class="tag tag-gc">180°</span>'
        : "";

      const courseTxt = leg ? `${leg.initial_course_deg.toFixed(1)}°` : "—";
      const distTxt = leg ? leg.distance_nm.toFixed(2) : "—";
      const radTxt = wp.leg.turn_radius_nm != null ? `${wp.leg.turn_radius_nm.toFixed(2)}` : "—";

      rows.push(`
        <tr data-wp-id="${wp.id}" class="${rowClasses.join(" ")}">
          <td>${String(i).padStart(3, "0")}</td>
          <td>${escapeHtml(wp.name || "—")}</td>
          <td>${fmt ? fmt.lat_dmm : wp.lat.toFixed(4)}</td>
          <td>${fmt ? fmt.lon_dmm : wp.lon.toFixed(4)}</td>
          <td>${legTag}</td>
          <td class="num">${courseTxt}</td>
          <td class="num">${distTxt}</td>
          <td class="num">${radTxt}</td>
          <td>${note}</td>
        </tr>
      `);
    }

    $("wpTableBody").innerHTML =
      rows.length > 0
        ? rows.join("")
        : '<tr><td colspan="9" class="empty-cell">Không tìm thấy waypoint phù hợp.</td></tr>';
  }

  function renderWarnings(warnings) {
    const el = $("warningsList");
    if (!warnings.length) {
      el.innerHTML = '<div class="empty-cell">Tuyến hợp lệ — không phát hiện cảnh báo an toàn.</div>';
      return;
    }
    el.innerHTML = warnings
      .map(
        (w) => `
      <div class="warn-item">
        <div class="warn-code">[${escapeHtml(w.code)}] &bull; WP #${w.waypoint_id}</div>
        <div class="warn-msg">${escapeHtml(w.message)}</div>
      </div>`
      )
      .join("");
  }

  // Offline Mini-Map with Anti-Meridian Unwrapping
  function unwrapTrack(waypoints) {
    const pts = [];
    if (!waypoints.length) return pts;
    let prevLon = waypoints[0].lon;
    let accLon = prevLon;
    pts.push({ ...waypoints[0], uLon: accLon });
    for (let i = 1; i < waypoints.length; i++) {
      let diff = waypoints[i].lon - prevLon;
      if (diff > 180) diff -= 360;
      if (diff < -180) diff += 360;
      accLon += diff;
      prevLon = waypoints[i].lon;
      pts.push({ ...waypoints[i], uLon: accLon });
    }
    return pts;
  }

  function fitMapToRoute() {
    if (!state.data) return;
    const pts = unwrapTrack(state.data.comparison.subdivided_route.waypoints);
    let minLon = Infinity, maxLon = -Infinity, minLat = Infinity, maxLat = -Infinity;
    for (const p of pts) {
      if (p.uLon < minLon) minLon = p.uLon;
      if (p.uLon > maxLon) maxLon = p.uLon;
      if (p.lat < minLat) minLat = p.lat;
      if (p.lat > maxLat) maxLat = p.lat;
    }
    const lonSpan = Math.max(2, maxLon - minLon);
    const latSpan = Math.max(2, maxLat - minLat);
    state.map.bounds = {
      minLon: minLon - lonSpan * 0.08,
      maxLon: maxLon + lonSpan * 0.08,
      minLat: Math.max(-85, minLat - latSpan * 0.14),
      maxLat: Math.min(85, maxLat + latSpan * 0.14),
    };
    state.map.scale = 1;
    state.map.offsetX = 0;
    state.map.offsetY = 0;
    drawMap();
  }

  function drawMap() {
    const rect = elCanvas.parentElement.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(100, Math.floor(rect.width));
    const h = Math.max(100, Math.floor(rect.height));
    if (elCanvas.width !== Math.floor(w * dpr) || elCanvas.height !== Math.floor(h * dpr)) {
      elCanvas.width = Math.floor(w * dpr);
      elCanvas.height = Math.floor(h * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const cs = getComputedStyle(document.documentElement);
    ctx.fillStyle = cs.getPropertyValue("--canvas-bg").trim();
    ctx.fillRect(0, 0, w, h);

    if (!state.data || !state.map.bounds) return;

    const b = state.map.bounds;
    const lonSpan = b.maxLon - b.minLon;
    const latSpan = b.maxLat - b.minLat;
    const pad = 26;
    const baseScale = Math.min((w - pad * 2) / lonSpan, (h - pad * 2) / latSpan);
    const s = baseScale * state.map.scale;
    const midLon = 0.5 * (b.minLon + b.maxLon);
    const midLat = 0.5 * (b.minLat + b.maxLat);

    const project = (uLon, lat) => ({
      x: w * 0.5 + (uLon - midLon) * s + state.map.offsetX,
      y: h * 0.5 - (lat - midLat) * s + state.map.offsetY,
    });

    // Draw Graticule
    const step = lonSpan / state.map.scale > 90 ? 30 : lonSpan / state.map.scale > 30 ? 15 : 5;
    ctx.lineWidth = 1;
    ctx.font = "10px Consolas, monospace";
    ctx.fillStyle = cs.getPropertyValue("--text-muted").trim();

    const startLon = Math.floor((b.minLon - 30) / step) * step;
    const endLon = Math.ceil((b.maxLon + 30) / step) * step;
    for (let lon = startLon; lon <= endLon; lon += step) {
      const p = project(lon, 0);
      if (p.x < -20 || p.x > w + 20) continue;
      ctx.strokeStyle = Math.abs(lon % 180) < 1e-6
        ? cs.getPropertyValue("--canvas-axis").trim()
        : cs.getPropertyValue("--canvas-grid").trim();
      ctx.beginPath();
      ctx.moveTo(p.x, 0);
      ctx.lineTo(p.x, h);
      ctx.stroke();

      let norm = ((lon + 180) % 360 + 360) % 360 - 180;
      if (norm === -180) norm = 180;
      const lbl = norm === 0 ? "0°" : `${Math.abs(norm)}°${norm > 0 ? "E" : "W"}`;
      ctx.fillText(lbl, p.x + 3, h - 6);
    }

    for (let lat = -75; lat <= 75; lat += step) {
      const p = project(midLon, lat);
      if (p.y < -20 || p.y > h + 20) continue;
      ctx.strokeStyle = lat === 0
        ? cs.getPropertyValue("--canvas-axis").trim()
        : cs.getPropertyValue("--canvas-grid").trim();
      ctx.beginPath();
      ctx.moveTo(0, p.y);
      ctx.lineTo(w, p.y);
      ctx.stroke();
      const lbl = lat === 0 ? "EQ" : `${Math.abs(lat)}°${lat > 0 ? "N" : "S"}`;
      ctx.fillText(lbl, 4, p.y - 3);
    }

    // Draw Original Track (dashed)
    const origPts = unwrapTrack(state.data.comparison.original_route.waypoints);
    if (origPts.length > 1) {
      ctx.save();
      ctx.setLineDash([5, 4]);
      ctx.strokeStyle = cs.getPropertyValue("--track-orig").trim();
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      origPts.forEach((p, idx) => {
        const sp = project(p.uLon, p.lat);
        if (idx === 0) ctx.moveTo(sp.x, sp.y);
        else ctx.lineTo(sp.x, sp.y);
      });
      ctx.stroke();
      ctx.restore();
    }

    // Draw Subdivided RL Track (solid)
    const subPts = unwrapTrack(state.data.comparison.subdivided_route.waypoints);
    const coordMap = new Map(state.data.formatted_coords.map((c) => [c.id, c]));
    state.map.screenPoints = [];

    if (subPts.length > 1) {
      ctx.strokeStyle = cs.getPropertyValue("--track-rl").trim();
      ctx.lineWidth = 2;
      ctx.beginPath();
      subPts.forEach((p, idx) => {
        const sp = project(p.uLon, p.lat);
        if (idx === 0) ctx.moveTo(sp.x, sp.y);
        else ctx.lineTo(sp.x, sp.y);
      });
      ctx.stroke();
    }

    // Draw Waypoint Markers
    const colOrig = cs.getPropertyValue("--dot-orig").trim();
    const colGen = cs.getPropertyValue("--dot-gen").trim();
    const colVtx = cs.getPropertyValue("--dot-vtx").trim();

    subPts.forEach((p, idx) => {
      const sp = project(p.uLon, p.lat);
      const fmt = coordMap.get(p.id);
      state.map.screenPoints.push({
        x: sp.x,
        y: sp.y,
        idx,
        wp: p,
        latDmm: fmt ? fmt.lat_dmm : `${p.lat.toFixed(3)}`,
        lonDmm: fmt ? fmt.lon_dmm : `${p.lon.toFixed(3)}`,
      });

      const isSel = state.selectedWpId === p.id;
      if (isSel) {
        ctx.strokeStyle = colVtx;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(sp.x, sp.y, 9, 0, Math.PI * 2);
        ctx.stroke();
      }

      if (p.is_vertex) {
        ctx.fillStyle = colVtx;
        ctx.save();
        ctx.translate(sp.x, sp.y);
        ctx.rotate(Math.PI / 4);
        ctx.fillRect(-4.5, -4.5, 9, 9);
        ctx.restore();
        ctx.fillStyle = colVtx;
        ctx.font = "bold 10px Consolas, monospace";
        ctx.fillText("VTX", sp.x + 8, sp.y - 6);
      } else if (p.is_generated) {
        ctx.fillStyle = colGen;
        ctx.beginPath();
        ctx.arc(sp.x, sp.y, 4, 0, Math.PI * 2);
        ctx.fill();
      } else {
        ctx.fillStyle = colOrig;
        ctx.beginPath();
        ctx.arc(sp.x, sp.y, idx === 0 || idx === subPts.length - 1 ? 4.5 : 2.3, 0, Math.PI * 2);
        ctx.fill();
      }
    });
  }

  function escapeHtml(str) {
    return String(str)
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  }

  // Event Wiring
  $("btnOpenRtz").addEventListener("click", async () => {
    if (!invoke) return;
    try {
      const payload = await invoke("open_rtz_dialog");
      if (payload) loadRtzPayload(payload);
    } catch (err) {
      setStatus(`Không thể mở file: ${err}`, "err");
    }
  });

  $("dropzone").addEventListener("click", () => $("btnOpenRtz").click());

  $("btnSample").addEventListener("click", async () => {
    if (!invoke || !state.samplePath) return;
    try {
      const payload = await invoke("read_rtz_path", { path: state.samplePath });
      loadRtzPayload(payload);
    } catch (err) {
      setStatus(`Không thể đọc file mẫu: ${err}`, "err");
    }
  });

  $("btnExportJrc").addEventListener("click", async () => {
    if (!invoke || !state.data) return;
    try {
      const base = (state.fileName || "route").replace(/\.[^.]+$/, "");
      const saved = await invoke("save_jrc_csv_dialog", {
        defaultName: base,
        route: state.data.comparison.subdivided_route,
        options: buildJrcOptions(),
      });
      if (saved) setStatus(`Đã lưu JRC CSV: ${saved}`, "ok");
    } catch (err) {
      setStatus(`Lỗi xuất JRC CSV: ${err}`, "err");
    }
  });

  $("btnExportFuruno").addEventListener("click", async () => {
    if (!invoke || !state.data) return;
    try {
      const base = (state.fileName || "route").replace(/\.[^.]+$/, "");
      const saved = await invoke("save_furuno_txt_dialog", {
        defaultName: base,
        route: state.data.comparison.subdivided_route,
        options: buildFurunoOptions(),
      });
      if (saved) setStatus(`Đã lưu Furuno TXT: ${saved}`, "ok");
    } catch (err) {
      setStatus(`Lỗi xuất Furuno TXT: ${err}`, "err");
    }
  });

  $("btnExportRtz").addEventListener("click", async () => {
    if (!invoke || !state.data) return;
    try {
      const base = (state.fileName || "route").replace(/\.[^.]+$/, "");
      const saved = await invoke("save_rtz_dialog", {
        defaultName: base,
        route: state.data.comparison.subdivided_route,
      });
      if (saved) setStatus(`Đã lưu RTZ: ${saved}`, "ok");
    } catch (err) {
      setStatus(`Lỗi xuất RTZ: ${err}`, "err");
    }
  });

  $("btnExportXlsx").addEventListener("click", async () => {
    if (!invoke || !state.data) return;
    try {
      const base = (state.fileName || "route").replace(/\.[^.]+$/, "");
      const saved = await invoke("save_xlsx_dialog", {
        defaultName: base,
        route: state.data.comparison.subdivided_route,
      });
      if (saved) setStatus(`Đã lưu Excel XLSX: ${saved}`, "ok");
    } catch (err) {
      setStatus(`Lỗi xuất Excel XLSX: ${err}`, "err");
    }
  });

  $("btnNightMode").addEventListener("click", () => {
    const html = document.documentElement;
    const isNight = html.getAttribute("data-theme") === "night";
    html.setAttribute("data-theme", isNight ? "ocean" : "night");
    $("btnNightMode").textContent = isNight ? "Night Vision" : "Day Ocean";
    drawMap();
  });

  // Drag & Drop (browser file drop fallback)
  const dz = $("dropzone");
  ["dragenter", "dragover"].forEach((ev) =>
    dz.addEventListener(ev, (e) => {
      e.preventDefault();
      dz.classList.add("dragover");
    })
  );
  ["dragleave", "drop"].forEach((ev) =>
    dz.addEventListener(ev, (e) => {
      e.preventDefault();
      dz.classList.remove("dragover");
    })
  );
  dz.addEventListener("drop", async (e) => {
    const file = e.dataTransfer?.files?.[0];
    if (!file) return;
    const text = await file.text();
    loadRtzPayload({ file_name: file.name, file_path: file.name, xml_content: text });
  });

  // Subdivision & Export Parameter Auto-Recalculate
  $("criterionGroup").addEventListener("click", (e) => {
    const btn = e.target.closest(".seg-btn");
    if (!btn) return;
    document.querySelectorAll(".seg-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    state.criterionMode = btn.dataset.mode;
    const stepInput = $("inputStep");
    if (state.criterionMode === "distance") {
      $("stepLabel").textContent = "Bước cự ly (NM)";
      if (parseFloat(stepInput.value) <= 30) stepInput.value = "300";
    } else if (state.criterionMode === "latitude") {
      $("stepLabel").textContent = "Bước vĩ độ (°)";
      if (parseFloat(stepInput.value) > 30) stepInput.value = "5";
    } else {
      $("stepLabel").textContent = "Bước kinh độ (°)";
      if (parseFloat(stepInput.value) > 30) stepInput.value = "5";
    }
    processCurrentRoute(false);
  });

  let recalcTimer = null;
  const triggerRecalc = () => {
    clearTimeout(recalcTimer);
    recalcTimer = setTimeout(() => processCurrentRoute(false), 180);
  };

  [
    "inputStep", "inputMinLeg", "inputSpeed", "inputGap", "chkOnlyGc", "chkVertex",
    "chkLongRl", "inputRlMax", "inputRlTarget",
    "jrcXtd", "jrcArrRad", "jrcSpeed", "jrcTurnRad", "jrcRot", "jrcTz",
    "furSpeed", "furMaxSpeed", "furTurnRad", "furChnLimit",
  ].forEach((id) => {
    $(id).addEventListener("input", triggerRecalc);
    $(id).addEventListener("change", triggerRecalc);
  });

  // Tabs
  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.dataset.tab;
      document.querySelectorAll(".tab-btn").forEach((b) => b.classList.remove("active"));
      document.querySelectorAll(".tab-content").forEach((c) => c.classList.remove("active"));
      btn.classList.add("active");
      $(`tab-${target}`).classList.add("active");
      $("tableFilters").style.display = target === "table" ? "flex" : "none";
    });
  });

  $("searchWp").addEventListener("input", renderTable);
  $("filterWpType").addEventListener("change", renderTable);

  $("wpTableBody").addEventListener("click", (e) => {
    const tr = e.target.closest("tr[data-wp-id]");
    if (!tr) return;
    state.selectedWpId = parseInt(tr.dataset.wpId, 10);
    renderTable();
    drawMap();
  });

  $("btnCopyJrc").addEventListener("click", async () => {
    if (!state.data) return;
    await navigator.clipboard.writeText(state.data.jrc_preview);
    setStatus("Đã copy nội dung JRC CSV vào clipboard.", "ok");
  });

  $("btnCopyFuruno").addEventListener("click", async () => {
    if (!state.data) return;
    await navigator.clipboard.writeText(state.data.furuno_preview);
    setStatus("Đã copy nội dung Furuno TXT vào clipboard.", "ok");
  });

  $("btnCopyRtz").addEventListener("click", async () => {
    if (!state.data) return;
    await navigator.clipboard.writeText(state.data.rtz_preview);
    setStatus("Đã copy nội dung RTZ XML vào clipboard.", "ok");
  });

  // Map Zoom & Pan
  $("btnZoomIn").addEventListener("click", () => {
    state.map.scale = Math.min(20, state.map.scale * 1.35);
    drawMap();
  });
  $("btnZoomOut").addEventListener("click", () => {
    state.map.scale = Math.max(0.5, state.map.scale / 1.35);
    drawMap();
  });
  $("btnFitMap").addEventListener("click", fitMapToRoute);

  elCanvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    state.map.scale = Math.max(0.5, Math.min(25, state.map.scale * factor));
    drawMap();
  }, { passive: false });

  elCanvas.addEventListener("mousedown", (e) => {
    state.map.dragging = true;
    state.map.lastX = e.clientX;
    state.map.lastY = e.clientY;
  });

  window.addEventListener("mouseup", () => {
    state.map.dragging = false;
  });

  window.addEventListener("mousemove", (e) => {
    if (state.map.dragging) {
      state.map.offsetX += e.clientX - state.map.lastX;
      state.map.offsetY += e.clientY - state.map.lastY;
      state.map.lastX = e.clientX;
      state.map.lastY = e.clientY;
      drawMap();
      return;
    }

    const rect = elCanvas.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    if (mx < 0 || my < 0 || mx > rect.width || my > rect.height) {
      elTooltip.style.display = "none";
      return;
    }

    let nearest = null;
    let bestD2 = 144; // 12px radius
    for (const pt of state.map.screenPoints) {
      const d2 = (pt.x - mx) ** 2 + (pt.y - my) ** 2;
      if (d2 < bestD2) {
        bestD2 = d2;
        nearest = pt;
      }
    }

    if (nearest) {
      const label = nearest.wp.name ? ` — ${nearest.wp.name}` : "";
      elTooltip.innerHTML = `<strong>WP${String(nearest.idx).padStart(3, "0")}${escapeHtml(label)}</strong><br/>${nearest.latDmm} &nbsp; ${nearest.lonDmm}`;
      elTooltip.style.left = `${Math.min(rect.width - 210, mx + 12)}px`;
      elTooltip.style.top = `${Math.max(8, my - 36)}px`;
      elTooltip.style.display = "block";
    } else {
      elTooltip.style.display = "none";
    }
  });

  window.addEventListener("resize", drawMap);

  // Startup: check if sample AtoBviaCVoyage.rtz exists nearby
  (async function init() {
    if (!invoke) {
      setStatus("Cảnh báo: Không tìm thấy Tauri runtime.", "err");
      return;
    }
    try {
      const sample = await invoke("find_sample_rtz");
      if (sample) {
        state.samplePath = sample;
        $("btnSample").style.display = "inline-block";
      }
    } catch (_) {
      // ignore
    }
  })();
})();
