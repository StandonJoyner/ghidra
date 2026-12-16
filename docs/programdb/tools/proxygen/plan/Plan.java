package plan;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import model.Json;
import model.ProxyException;
import model.Surface;

/**
 * 迁移计划 {@code ghidra.proxy.plan/1} 与类型表 {@code ghidra.proxy.typemap/1} 的读取与校验。
 *
 * <p>失败关闭：{@code proxy} 类成员的每个方法都必须在计划里有 {@code route}；计划里出现清单
 * 没有的成员＝孤儿条目，一律 {@code E_PLAN_INCOMPLETE}（不走"跳过并继续"）。
 */
public final class Plan {

	public static final String PLAN_FORMAT = "ghidra.proxy.plan/1";
	public static final String TYPEMAP_FORMAT = "ghidra.proxy.typemap/1";

	public static final String ROUTE_WIRE = "wire";
	public static final String ROUTE_UNSUPPORTED = "unsupported";

	/** 一个类的迁移模式。 */
	public record ClassPlan(String fqn, String mode, String base, String helper, String handle,
			List<String> backends, String terminal) {
	}

	/** 成员级路由。 */
	public record MemberRoute(String owner, String method, String descriptor, String route) {
		public String key() {
			return owner + "#" + method + descriptor;
		}
	}

	private final List<ClassPlan> classes;
	private final List<MemberRoute> members;
	private final Map<String, String> javaTypes;

	private Plan(List<ClassPlan> classes, List<MemberRoute> members,
			Map<String, String> javaTypes) {
		this.classes = List.copyOf(classes);
		this.members = List.copyOf(members);
		this.javaTypes = Map.copyOf(javaTypes);
	}

	public List<ClassPlan> classes() {
		return classes;
	}

	public List<MemberRoute> members() {
		return members;
	}

	public ClassPlan classPlan(String fqn) {
		for (ClassPlan c : classes) {
			if (c.fqn().equals(fqn)) {
				return c;
			}
		}
		return null;
	}

	/** 生成类的方法路由；构造器不要求路由（固定 super(handle)）。 */
	public String route(String owner, String method, String descriptor) {
		for (MemberRoute r : members) {
			if (r.owner().equals(owner) && r.method().equals(method) &&
				r.descriptor().equals(descriptor)) {
				return r.route();
			}
		}
		return null;
	}

	/** 描述符里的原始类类型→Java 源写法；缺项即 {@code E_TYPE_UNMAPPED}。 */
	public String javaType(String descriptor) {
		String t = javaTypes.get(descriptor);
		if (t == null) {
			throw new ProxyException("E_TYPE_UNMAPPED",
				"type-map has no Java spelling for descriptor " + descriptor, 2);
		}
		return t;
	}

	public boolean hasJavaType(String descriptor) {
		return javaTypes.containsKey(descriptor);
	}

	// ---------------------------------------------------------------- 解析

	/**
	 * 读计划与类型表，并做完整性校验。
	 *
	 * @param planText 计划文本
	 * @param typeMapText 类型表文本
	 * @param manifestEntries 清单声明面（校验目标）
	 */
	public static Plan parse(String planText, String typeMapText,
			List<Surface.Type> manifestEntries) {
		Json root = json(planText, "plan");
		String format = root.stringOr("format", null);
		if (!PLAN_FORMAT.equals(format)) {
			throw new ProxyException("E_PLAN_FORMAT",
				"unknown plan format: " + format + " (expected " + PLAN_FORMAT + ")", 2);
		}
		List<ClassPlan> classes = new ArrayList<>();
		for (Json c : root.listOr("classes")) {
			String fqn = c.stringOr("fqn", null);
			String mode = c.stringOr("mode", "conform");
			List<String> backends = c.stringsOr("backends");
			classes.add(new ClassPlan(fqn, mode, c.stringOr("base", null),
				c.stringOr("helper", "MemoryProxy"), c.stringOr("handle", "long"),
				backends.isEmpty() ? List.of("java") : backends, c.stringOr("terminal", null)));
		}
		List<MemberRoute> members = new ArrayList<>();
		for (Json m : root.listOr("members")) {
			members.add(new MemberRoute(m.stringOr("class", null), m.stringOr("method", null),
				m.stringOr("descriptor", null), m.stringOr("route", null)));
		}

		Json tm = json(typeMapText, "type-map");
		String tmFormat = tm.stringOr("format", null);
		if (!TYPEMAP_FORMAT.equals(tmFormat)) {
			throw new ProxyException("E_TYPEMAP_FORMAT",
				"unknown type-map format: " + tmFormat + " (expected " + TYPEMAP_FORMAT + ")", 2);
		}
		Map<String, String> javaTypes = new LinkedHashMap<>();
		Json javaNode = tm.get("java");
		if (javaNode != null) {
			for (Map.Entry<String, Json> e : javaNode.object().entrySet()) {
				javaTypes.put(e.getKey(), e.getValue().asString());
			}
		}
		Plan plan = new Plan(classes, members, javaTypes);
		plan.validate(manifestEntries);
		return plan;
	}

	private static Json json(String text, String what) {
		try {
			return Json.parse(text);
		}
		catch (IllegalArgumentException e) {
			throw new ProxyException("E_PLAN_FORMAT",
				what + " is not valid JSON: " + e.getMessage(), 2);
		}
	}

	/** 完整性校验：路由齐全且无孤儿；proxy 类必须有 base（Mode B）。 */
	private void validate(List<Surface.Type> manifestEntries) {
		Map<String, Surface.Type> byFqn = new LinkedHashMap<>();
		for (Surface.Type t : manifestEntries) {
			byFqn.put(t.fqn, t);
		}
		for (ClassPlan c : classes) {
			if (!"proxy".equals(c.mode())) {
				continue;
			}
			Surface.Type t = byFqn.get(c.fqn());
			if (t == null) {
				throw new ProxyException("E_PLAN_INCOMPLETE",
					"plan targets a class that is not in the manifest: " + c.fqn(), 2);
			}
			if (c.base() == null) {
				throw new ProxyException("E_PLAN_INCOMPLETE",
					"proxy class " + c.fqn() + " has no base class (Mode B requires one)", 2);
			}
			for (Surface.Member m : t.members) {
				if (m.kind == Surface.MemberKind.NESTED &&
					(!"class".equals(nestedKind(byFqn, m)))) {
					throw new ProxyException("E_PLAN_INCOMPLETE",
						"nested " + m.name + " of " + c.fqn() + " is not a plain class; M0 does not " +
							"generate interfaces/enums/records",
						2);
				}
				if (m.kind != Surface.MemberKind.METHOD || m.bridge || m.synthetic) {
					continue;
				}
				String route = route(c.fqn(), m.name, m.descriptor);
				if (route == null) {
					throw new ProxyException("E_PLAN_INCOMPLETE",
						"no route for " + c.fqn() + "#" + m.name + m.descriptor, 2);
				}
				if (!ROUTE_WIRE.equals(route) && !ROUTE_UNSUPPORTED.equals(route)) {
					throw new ProxyException("E_PLAN_INCOMPLETE",
						"unknown route '" + route + "' for " + c.fqn() + "#" + m.name +
							m.descriptor,
						2);
				}
			}
		}
		// 孤儿条目：计划里有、清单里没有 → 视为过期，直接失败（与 exceptions stale 同口径）。
		for (MemberRoute r : members) {
			Surface.Type t = byFqn.get(r.owner());
			if (t == null) {
				throw new ProxyException("E_PLAN_INCOMPLETE",
					"route targets a class that is not in the manifest: " + r.owner(), 2);
			}
			boolean found = false;
			for (Surface.Member m : t.members) {
				if (m.name.equals(r.method()) && m.descriptor.equals(r.descriptor())) {
					found = true;
					break;
				}
			}
			if (!found) {
				throw new ProxyException("E_PLAN_INCOMPLETE",
					"route is stale: " + r.owner() + "#" + r.method() + r.descriptor(), 2);
			}
		}
	}

	private static String nestedKind(Map<String, Surface.Type> byFqn, Surface.Member nested) {
		String fqn = nested.descriptor.substring(1, nested.descriptor.length() - 1)
				.replace('/', '.')
				.replace('$', '.');
		Surface.Type t = byFqn.get(fqn);
		return t == null ? null : t.kind;
	}
}
